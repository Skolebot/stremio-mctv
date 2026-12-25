//! What the app looks like is built into it: it starts at once that way, and draws fast. The same look
//! also lies beside it in the `ui` folder, to be changed without building anything. When a file in there
//! is newer than the program, a second copy of the program takes over, `stremio_look`, which is a library
//! made from the same source with the `live-look` feature: that one reads its look from the folder.

#[cfg(not(feature = "live-look"))]
pub use built_in::changed_look;
#[cfg(feature = "live-look")]
pub use from_files::{main_file, started};

/// Says "use the look you were built with" to a program that is started because the other one couldn't.
const BUILT_IN: &str = "STREMIO_TV_BUILT_IN_LOOK";
/// What the library ends with when its files couldn't be read as a look.
const NOT_A_LOOK: i32 = 77;

#[cfg(not(feature = "live-look"))]
mod built_in {
    use std::{
        path::Path,
        time::{Duration, SystemTime},
    };

    #[cfg(windows)]
    const LIBRARY: &str = "stremio_look.dll";
    #[cfg(not(windows))]
    const LIBRARY: &str = "libstremio_look.so";

    /// Runs the app with the look in the `ui` folder if that was changed, until it is closed.
    /// Returns what it ended with, or nothing if this program can go on by itself.
    pub fn changed_look() -> Option<i32> {
        if std::env::var_os(super::BUILT_IN).is_some() {
            return None;
        }
        let program = std::env::current_exe().ok()?;
        let folder = program.parent()?;
        let library = folder.join(LIBRARY);
        let built = program.metadata().ok()?.modified().ok()?;
        if !library.is_file() || !newer_than(&folder.join("ui"), built + Duration::from_secs(60)) {
            return None;
        }
        // SAFETY: it is this very program again. It takes nothing and gives back a number.
        let ended = unsafe {
            let library = libloading::Library::new(&library).ok()?;
            let run: libloading::Symbol<unsafe extern "C" fn() -> i32> =
                library.get(b"stremio_look\0").ok()?;
            let ended = run();
            // Its threads may still be running; it goes when the program goes.
            std::mem::forget(library);
            ended
        };
        if ended == super::NOT_A_LOOK {
            let again = std::process::Command::new(&program)
                .args(std::env::args_os().skip(1))
                .env(super::BUILT_IN, "1")
                .spawn();
            return Some(i32::from(again.is_err()));
        }
        Some(ended)
    }

    /// Whether anything in the folder was changed after `time`.
    fn newer_than(folder: &Path, time: SystemTime) -> bool {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let Ok(about) = entry.metadata() else {
                return false;
            };
            if about.is_dir() {
                newer_than(&entry.path(), time)
            } else {
                about.modified().is_ok_and(|changed| changed > time)
            }
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_a_later_change_counts() {
            let folder = std::env::temp_dir().join(format!("look-{}", std::process::id()));
            std::fs::create_dir_all(folder.join("pages")).unwrap();
            std::fs::write(folder.join("pages").join("a.slint"), "x").unwrap();
            let now = SystemTime::now();
            assert!(!newer_than(&folder, now + Duration::from_secs(60)));
            assert!(newer_than(&folder, now - Duration::from_secs(60)));
            assert!(!newer_than(&folder.join("none"), SystemTime::UNIX_EPOCH));
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}

#[cfg(feature = "live-look")]
mod from_files {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicBool, Ordering},
    };

    static STARTED: AtomicBool = AtomicBool::new(false);

    /// The files made a window: from here on it is the app that runs.
    pub fn started() {
        STARTED.store(true, Ordering::Relaxed);
    }

    /// The interface's main file.
    pub fn main_file() -> PathBuf {
        std::env::var_os("STREMIO_TV_LOOK")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("ui")))
            .unwrap_or_else(|| PathBuf::from("ui"))
            .join("app.slint")
    }

    /// What the program calls in the library.
    #[unsafe(no_mangle)]
    pub extern "C" fn stremio_look() -> i32 {
        match crate::main() {
            Ok(()) => 0,
            Err(_) if !STARTED.load(Ordering::Relaxed) => super::NOT_A_LOOK,
            Err(_) => 1,
        }
    }
}
