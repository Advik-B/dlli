//! Declaring a file's exports off the UI thread: writing `decls\<file>.h`
//! the first time, bringing the lines dlli wrote there up to date, and
//! "+ Add N undeclared". Each is a thread with a [`Progress`] the
//! Declarations tab draws as a bar; dropping the job cancels it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::ctype::cparse;
use crate::pe::PeDoc;
use crate::sigs::Sources;
use crate::sigs::generate::{self, Progress};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// There was no header: one with every export.
    New,
    /// Lines dlli wrote, brought up to date.
    Refresh,
    /// The exports the header doesn't declare, for its end.
    Add,
}

pub(super) enum Done {
    /// The whole file, to write if it's still as it was.
    Write { text: String, msg: String },
    /// Text for the end of the editor's file.
    Append { text: String, n: usize },
    /// Nothing to change.
    Nothing,
}

pub(super) struct Job {
    pub generation: u64,
    pub path: PathBuf,
    pub kind: Kind,
    /// The file on disk when it started (None: there was none), so what's
    /// written doesn't replace something newer.
    pub was: Option<String>,
    pub progress: Arc<Progress>,
    rx: Receiver<Done>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) enum Poll {
    Running,
    Done(Done),
    /// It stopped without an answer (it panicked).
    Failed,
}

impl Job {
    fn spawn(
        generation: u64,
        path: PathBuf,
        kind: Kind,
        was: Option<String>,
        work: impl FnOnce(&Progress) -> Option<Done> + Send + 'static,
    ) -> Self {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        std::thread::Builder::new()
            .name("dlli-declare".into())
            .spawn(move || {
                if let Some(done) = work(&p) {
                    let _ = tx.send(done);
                }
            })
            .expect("a thread starts");
        Self {
            generation,
            path,
            kind,
            was,
            progress,
            rx,
        }
    }

    /// Writes a header for `doc` with every export declared.
    pub fn new_file(generation: u64, path: PathBuf, doc: PeDoc, s: Arc<Sources>) -> Self {
        let file = doc.file_name.clone();
        Self::spawn(generation, path, Kind::New, None, move |p| {
            let text = generate::generate(&doc, &s, p)?;
            let n = generate::unedited(&text).len();
            let msg = format!("declared {n} exports in decls\\{file}.h: edit them there");
            Some(Done::Write { text, msg })
        })
    }

    /// Brings the lines dlli wrote in `old` (the header now) up to date.
    pub fn refresh(
        generation: u64,
        path: PathBuf,
        old: String,
        doc: PeDoc,
        s: Arc<Sources>,
    ) -> Self {
        let file = doc.file_name.clone();
        let text = old.clone();
        Self::spawn(generation, path, Kind::Refresh, Some(old), move |p| {
            let changes = generate::refresh(&text, &doc, &s, p)?;
            if changes.is_empty() {
                return Some(Done::Nothing);
            }
            let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            // From the end, so the ranges before stay where they are. A
            // doc comment can come with a line, in lines of its own.
            for (r, line) in changes.iter().rev() {
                lines.splice(r.clone(), [line.replace('\n', nl)]);
            }
            let mut out = lines.join(nl);
            if text.ends_with('\n') {
                out.push_str(nl);
            }
            let n = changes.len();
            let msg = format!(
                "updated {n} declaration{} dlli wrote in decls\\{file}.h to what its \
                 PDB or Windows metadata (and its docs) say now",
                if n == 1 { "" } else { "s" }
            );
            Some(Done::Write { text: out, msg })
        })
    }

    /// Declares what `text` (the editor's, saved or not) doesn't.
    pub fn add(generation: u64, path: PathBuf, text: String, doc: PeDoc, s: Arc<Sources>) -> Self {
        Self::spawn(generation, path, Kind::Add, None, move |p| {
            let mut db = (*s.common).clone();
            let _ = cparse::parse(&mut db, &text, cparse::Mode::C);
            match generate::add_undeclared(&doc, &s, &db, p) {
                Some((text, n)) => Some(Done::Append { text, n }),
                None if p.cancel.load(Ordering::Relaxed) => None,
                None => Some(Done::Nothing),
            }
        })
    }

    pub fn poll(&self) -> Poll {
        match self.rx.try_recv() {
            Ok(d) => Poll::Done(d),
            Err(TryRecvError::Empty) => Poll::Running,
            Err(TryRecvError::Disconnected) => Poll::Failed,
        }
    }

    /// What it's doing, for the bar: "declaring exports".
    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind::New => "declaring exports",
            Kind::Refresh => "checking dlli's declarations",
            Kind::Add => "declaring the rest",
        }
    }
}
