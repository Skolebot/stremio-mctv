//! The system's own window for choosing a folder.

use std::path::PathBuf;

/// Asks for a folder; nothing if none was chosen. It waits for the person, so not for the event loop.
#[cfg(windows)]
pub fn folder() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::{
            Shell::{
                FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
                SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    };
    // SAFETY: plain COM: everything made here is let go before the thread's COM is.
    unsafe {
        let owner = GetForegroundWindow();
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let chosen = (|| {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog
                .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            dialog.Show(Some(owner)).ok()?;
            let name = dialog
                .GetResult()
                .ok()?
                .GetDisplayName(SIGDN_FILESYSPATH)
                .ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0.cast()));
            path
        })();
        CoUninitialize();
        chosen
    }
}

#[cfg(not(windows))]
pub fn folder() -> Option<PathBuf> {
    let answer = std::process::Command::new("zenity")
        .args(["--file-selection", "--directory"])
        .output()
        .ok()?;
    let path = String::from_utf8(answer.stdout).ok()?;
    let path = path.trim_end_matches('\n');
    (answer.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
}
