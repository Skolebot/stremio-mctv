//! Where a trailer on YouTube really streams from: asked once, and kept for as long as such links last.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const KEPT: Duration = Duration::from_secs(3 * 60 * 60);
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Direct {
    pub video: String,
    pub audio: Option<String>,
}

static ANSWERS: LazyLock<Mutex<HashMap<String, (Instant, Direct)>>> = LazyLock::new(Mutex::default);

fn answers() -> MutexGuard<'static, HashMap<String, (Instant, Direct)>> {
    ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `id`: YouTube's own number of the video, or a link that needs no asking.
pub async fn find(id: &str) -> Option<Direct> {
    if id.starts_with("http") {
        return Some(Direct { video: id.to_owned(), audio: None });
    }
    #[cfg(all(debug_assertions, not(target_os = "android")))]
    if std::env::var("TV_LAB").is_ok() {
        return Some(Direct { video: format!("https://films.lab/{id}.m3u8"), audio: None });
    }
    if let Some((_, known)) = answers().get(id).filter(|(when, _)| when.elapsed() < KEPT) {
        return Some(known.clone());
    }
    let began = Instant::now();
    let link = format!("https://www.youtube.com/watch?v={id}");
    let found = tokio::time::timeout(PATIENCE, crate::youtube::find(&link, true)).await.ok().flatten();
    tracing::info!(found = found.is_some(), elapsed_ms = began.elapsed().as_millis(), "trailer looked up");
    let found = found?;
    answers().insert(id.to_owned(), (Instant::now(), found.clone()));
    Some(found)
}

/// For a link that turned out not to open.
pub fn forget(id: &str) {
    answers().remove(id);
}
