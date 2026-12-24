//! With the `live-look` feature the interface is read from the `ui` folder
//! beside the program when it starts, and again whenever a file in it changes,
//! so its look can be changed without building the program again.

use std::path::PathBuf;

/// The interface's main file.
pub fn main_file() -> PathBuf {
    std::env::var_os("STREMIO_TV_LOOK")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("ui")))
        .unwrap_or_else(|| PathBuf::from("ui"))
        .join("app.slint")
}
