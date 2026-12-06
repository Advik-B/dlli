//! The Open and Save dialogs: Windows' own, through `IFileOpenDialog` and
//! `IFileSaveDialog`.
//!
//! In the 32-bit build Windows shows SysWOW64's files under the name
//! System32, in the dialog as everywhere else. So whenever the dialog gets
//! to System32 (or a folder in it) it's sent on to the same place under
//! Sysnative, the real folder, and a file picked there comes back named by
//! System32. The 64-bit build sees System32 as it is, and nothing changes.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE, FOLDERID_Documents, FOS_FILEMUSTEXIST,
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FileOpenDialog, FileSaveDialog,
    IFileDialog, IFileDialogEvents, IFileDialogEvents_Impl, IFileOpenDialog, IFileSaveDialog,
    IShellItem, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem,
    SIGDN_FILESYSPATH,
};
use windows_core::{HSTRING, PCWSTR, Ref, implement};

use crate::pe::deps::{native, shown};

/// Asks for a file to open. `filters` are (label, `*.dll;*.exe`) pairs.
/// `Ok(None)` when it's cancelled; `Err` when the dialog couldn't be shown.
pub fn pick(
    title: &str,
    filters: &[(&str, &str)],
    dir: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    unsafe {
        // Already initialised on the UI thread, most likely; S_FALSE says so.
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let picked = show(title, filters, dir);
        if init.is_ok() {
            CoUninitialize();
        }
        picked.map(|p| p.map(|p| shown(&p)))
    }
}

unsafe fn show(
    title: &str,
    filters: &[(&str, &str)],
    dir: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    unsafe {
        let failed = |e: windows_core::Error| format!("the Open dialog failed: {}", e.message());
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        let opts = dlg.GetOptions().map_err(failed)?;
        dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST)
            .map_err(failed)?;
        dlg.SetTitle(&HSTRING::from(title)).map_err(failed)?;
        // The strings must live until the dialog has read them.
        let names: Vec<(HSTRING, HSTRING)> = filters
            .iter()
            .map(|(label, spec)| (HSTRING::from(*label), HSTRING::from(*spec)))
            .collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .map(|(n, s)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(n.as_ptr()),
                pszSpec: PCWSTR(s.as_ptr()),
            })
            .collect();
        dlg.SetFileTypes(&specs).map_err(failed)?;
        if let Some(item) = dir.and_then(|d| item(&native(d))) {
            let _ = dlg.SetFolder(&item);
        }
        let events: IFileDialogEvents = Redirect.into();
        let cookie = dlg.Advise(&events).ok();
        let shown = dlg.Show(None);
        if let Some(c) = cookie {
            let _ = dlg.Unadvise(c);
        }
        // Cancelling is an error to COM, not to us.
        if shown.is_err() {
            return Ok(None);
        }
        Ok(dlg.GetResult().ok().and_then(|r| path_of(&r)))
    }
}

/// Names the Save dialog to Windows, which remembers its folder by it.
const SAVE_GUID: windows_core::GUID =
    windows_core::GUID::from_u128(0x6d1f3c2a_8b4e_4c7a_9f2d_5e0b7a1c3d44);

/// Asks where to save a file, suggesting `name`; `filters` as for `pick`, the
/// first giving the extension a typed name without one gets. It asks before
/// overwriting. `Ok(None)` when it's cancelled.
pub fn save(title: &str, filters: &[(&str, &str)], name: &str) -> Result<Option<PathBuf>, String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let picked = show_save(title, filters, name);
        if init.is_ok() {
            CoUninitialize();
        }
        picked.map(|p| p.map(|p| shown(&p)))
    }
}

unsafe fn show_save(
    title: &str,
    filters: &[(&str, &str)],
    name: &str,
) -> Result<Option<PathBuf>, String> {
    unsafe {
        let failed = |e: windows_core::Error| format!("the Save dialog failed: {}", e.message());
        let dlg: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        let opts = dlg.GetOptions().map_err(failed)?;
        dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT)
            .map_err(failed)?;
        dlg.SetTitle(&HSTRING::from(title)).map_err(failed)?;
        let names: Vec<(HSTRING, HSTRING)> = filters
            .iter()
            .map(|(label, spec)| (HSTRING::from(*label), HSTRING::from(*spec)))
            .collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .map(|(n, s)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(n.as_ptr()),
                pszSpec: PCWSTR(s.as_ptr()),
            })
            .collect();
        dlg.SetFileTypes(&specs).map_err(failed)?;
        if let Some(ext) = filters
            .first()
            .and_then(|(_, spec)| spec.split(';').next())
            .and_then(|s| s.strip_prefix("*."))
        {
            dlg.SetDefaultExtension(&HSTRING::from(ext))
                .map_err(failed)?;
        }
        // Its own last folder, not the Open dialog's (often System32, where
        // nothing can be saved); Documents the first time.
        dlg.SetClientGuid(&SAVE_GUID).map_err(failed)?;
        if let Ok(docs) =
            SHGetKnownFolderItem::<IShellItem>(&FOLDERID_Documents, KF_FLAG_DEFAULT, None)
        {
            let _ = dlg.SetDefaultFolder(&docs);
        }
        dlg.SetFileName(&HSTRING::from(name)).map_err(failed)?;
        let events: IFileDialogEvents = Redirect.into();
        let cookie = dlg.Advise(&events).ok();
        let shown = dlg.Show(None);
        if let Some(c) = cookie {
            let _ = dlg.Unadvise(c);
        }
        if shown.is_err() {
            return Ok(None);
        }
        Ok(dlg.GetResult().ok().and_then(|r| path_of(&r)))
    }
}

fn item(p: &Path) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).ok() }
}

fn path_of(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let s = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = PathBuf::from(OsString::from_wide(s.as_wide()));
        CoTaskMemFree(Some(s.0 as *const _));
        Some(path)
    }
}

/// Sends the dialog from System32 on to Sysnative (see the module's notes).
#[implement(IFileDialogEvents)]
struct Redirect;

impl IFileDialogEvents_Impl for Redirect_Impl {
    fn OnFolderChange(&self, dlg: Ref<IFileDialog>) -> windows_core::Result<()> {
        let Some(dlg) = dlg.as_ref() else {
            return Ok(());
        };
        let Some(at) = unsafe { dlg.GetFolder() }.ok().and_then(|f| path_of(&f)) else {
            return Ok(());
        };
        let real = native(&at);
        if real != at
            && let Some(to) = item(&real)
        {
            unsafe { dlg.SetFolder(&to)? };
        }
        Ok(())
    }

    fn OnFileOk(&self, _: Ref<IFileDialog>) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnFolderChanging(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnShareViolation(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows_core::Result<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDE_SHAREVIOLATION_RESPONSE(0))
    }
    fn OnTypeChange(&self, _: Ref<IFileDialog>) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnOverwrite(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows_core::Result<FDE_OVERWRITE_RESPONSE> {
        Ok(FDE_OVERWRITE_RESPONSE(0))
    }
}
