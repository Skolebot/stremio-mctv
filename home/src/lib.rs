//! A home screen for Android TV that looks and moves like tvOS.

mod app;
mod draw;

#[cfg(target_os = "android")]
mod android;

pub use app::{Home, install, picture, said};
