//! What both television apps are made of: drawing, glass, words, motion, the remote, and the way to Android.

pub mod gfx;
mod run;
mod shaders;
mod signs;
mod text;

#[cfg(target_os = "android")]
pub mod android;
#[cfg(not(target_os = "android"))]
pub mod headless;

pub use gfx::*;
pub use run::{App, Press, after, cancel, later, now, since};
pub(crate) use run::{idle, work};

pub fn hash(words: &str) -> usize {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    words.hash(&mut hasher);
    hasher.finish() as usize
}
