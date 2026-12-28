//! Small things that are kept, each in a file of its own: by name, and by who is watching where that matters.

use crate::env;
use serde::{Serialize, de::DeserializeOwned};
use std::path::PathBuf;

fn file(name: &str) -> PathBuf {
    // (A name can hold a show's number or a profile's: only what is safe in a file's name stays as it is.)
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '~' }).collect();
    env::home().join("kept").join(format!("{safe}.json"))
}

pub fn text(name: &str) -> Option<String> {
    std::fs::read_to_string(file(name)).ok()
}

pub fn put_text(name: &str, text: &str) -> std::io::Result<()> {
    let file = file(name);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    env::write_whole(&file, text.as_bytes())
}

/// What was kept under this name, or how it begins.
pub fn get<T: DeserializeOwned + Default>(name: &str) -> T {
    text(name).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn put(name: &str, what: &impl Serialize) {
    let done = serde_json::to_string(what).map_err(std::io::Error::other).and_then(|text| put_text(name, &text));
    if let Err(error) = done {
        tracing::warn!(%error, "something could not be kept");
    }
}

/// As the PC app's parts ask for it (`app/src/db.rs`), for those that are used here too.
pub mod db {
    pub async fn get_setting(key: &str) -> std::io::Result<Option<String>> {
        Ok(super::text(key))
    }
    pub async fn set_setting(key: &str, value: &str) -> std::io::Result<()> {
        super::put_text(key, value)
    }
}
