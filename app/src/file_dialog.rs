//! The system's own windows for choosing a folder or a file, and for showing where one is.

use std::path::{Path, PathBuf};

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

/// Asks for the place and name of a new file, or for one that is there; nothing if none was
/// chosen. It waits for the person too.
#[cfg(windows)]
pub fn file(new: Option<&str>) -> Option<PathBuf> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            UI::{
                Shell::{
                    Common::COMDLG_FILTERSPEC, FOS_FORCEFILESYSTEM, FileOpenDialog, FileSaveDialog,
                    IFileDialog, SIGDN_FILESYSPATH,
                },
                WindowsAndMessaging::GetForegroundWindow,
            },
        },
        core::{HSTRING, w},
    };
    // SAFETY: as above.
    unsafe {
        let owner = GetForegroundWindow();
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let chosen = (|| {
            let kind = if new.is_some() { &FileSaveDialog } else { &FileOpenDialog };
            let dialog: IFileDialog = CoCreateInstance(kind, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog
                .SetOptions(dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM)
                .ok()?;
            dialog
                .SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Backup of Stremio TV"),
                    pszSpec: w!("*.zip"),
                }])
                .ok()?;
            if let Some(name) = new {
                dialog.SetFileName(&HSTRING::from(name)).ok()?;
                dialog.SetDefaultExtension(w!("zip")).ok()?;
            }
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
pub fn file(new: Option<&str>) -> Option<PathBuf> {
    let mut ask = std::process::Command::new("zenity");
    ask.arg("--file-selection");
    if let Some(name) = new {
        ask.args(["--save", "--filename", name]);
    }
    let answer = ask.output().ok()?;
    let path = String::from_utf8(answer.stdout).ok()?;
    let path = path.trim_end_matches('\n');
    (answer.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
}

/// Opens the folder with the file marked in it, as Windows' own programs do: a window that
/// shows the folder already comes to the front, instead of a second one.
pub fn show(file: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    if file.exists() && marked(file) {
        return Ok(());
    }
    open::that_detached(file.parent().unwrap_or(file))
}

#[cfg(windows)]
fn marked(file: &Path) -> bool {
    use windows::{
        Win32::{
            System::Com::{
                COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName},
        },
        core::HSTRING,
    };
    // SAFETY: as above; the name Windows gives the file is let go here.
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut item = std::ptr::null_mut();
        let shown = SHParseDisplayName(&HSTRING::from(file), None, &mut item, 0, None)
            .and_then(|()| SHOpenFolderAndSelectItems(item, None, 0));
        if let Err(error) = &shown {
            tracing::warn!(%error, "the file couldn't be marked in its folder");
        }
        CoTaskMemFree(Some(item.cast()));
        if ready {
            CoUninitialize();
        }
        shown.is_ok()
    }
}
