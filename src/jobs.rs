//! Helper processes that must not outlive dlli: live previews, language
//! servers. They go in one job that kills what's left in it when dlli exits.

use std::process::Child;

#[cfg(windows)]
pub fn tie(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// A handle as a number, so it can live in a static.
    struct Job(isize);

    // Never closed: Windows closes it when dlli exits, and the job kills
    // what is left in it.
    static JOB: OnceLock<Option<Job>> = OnceLock::new();
    let job = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        Some(Job(job as isize))
    });
    if let Some(job) = job {
        // SAFETY: the child's handle is open for as long as `child` lives.
        unsafe { AssignProcessToJobObject(job.0 as _, child.as_raw_handle()) };
    }
}

#[cfg(not(windows))]
pub fn tie(_: &Child) {}
