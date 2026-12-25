//! Remembers, for a few minutes, which sources the add-ons had for a title.
//!
//! Asking them again takes seconds, and coming back to a title or to the same
//! episode asks again. Kept in memory only, never on disk: these answers hold
//! links that belong to the person's own debrid account.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use http::{Method, request::Parts};
use serde::Deserialize;
use stremio_core::runtime::EnvError;
use tokio::sync::OnceCell;

use crate::sanitized_url_for_log;

const KEPT: Duration = Duration::from_secs(5 * 60);
const MAX_ANSWERS: usize = 96;

type Answer = Arc<OnceCell<Arc<Vec<u8>>>>;

static ANSWERS: LazyLock<Mutex<HashMap<String, (Instant, Answer)>>> = LazyLock::new(Mutex::default);

/// The address, if this asks an add-on for a title's sources.
pub(crate) fn wanted(parts: &Parts) -> Option<String> {
    let url = parts.uri.to_string();
    (parts.method == Method::GET && is_stream_list(&url)).then_some(url)
}

fn is_stream_list(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.path().ends_with(".json")
            && url.path().contains("/stream/")
    })
}

pub(crate) async fn fetch<OUT>(
    url: String,
    parts: &Parts,
    client: &reqwest::Client,
) -> Result<OUT, EnvError>
where
    for<'de> OUT: Deserialize<'de> + Send + 'static,
{
    let answer = answer(&url);
    let known = answer.initialized();
    // Two askers at the same time share one question.
    let body = answer
        .get_or_try_init(|| ask(&url, parts, client))
        .await?
        .clone();
    tracing::debug!(url = %sanitized_url_for_log(&url), known, "sources");
    if !has_sources(&body) {
        forget(&url);
    }
    serde_json::from_slice(&body).map_err(|error| EnvError::Fetch(error.to_string()))
}

fn answer(url: &str) -> Answer {
    let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    answers.retain(|_, (since, _)| since.elapsed() < KEPT);
    if answers.len() >= MAX_ANSWERS
        && let Some(oldest) = answers
            .iter()
            .min_by_key(|(_, (since, _))| *since)
            .map(|(url, _)| url.clone())
    {
        answers.remove(&oldest);
    }
    answers
        .entry(url.to_owned())
        .or_insert_with(|| (Instant::now(), Answer::default()))
        .1
        .clone()
}

fn forget(url: &str) {
    ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(url);
}

async fn ask(
    url: &str,
    parts: &Parts,
    client: &reqwest::Client,
) -> Result<Arc<Vec<u8>>, EnvError> {
    let log_url = sanitized_url_for_log(url);
    // An addon that asks many others waits for the slowest of them, often fifteen seconds:
    // giving up just then would throw all their sources away.
    let mut request = client.get(url).timeout(Duration::from_secs(60));
    for (name, value) in &parts.headers {
        request = request.header(name.as_str(), value.as_bytes());
    }
    let started = Instant::now();
    let response = request.send().await.map_err(|error| {
        let error = error.without_url();
        tracing::error!(url = %log_url, error = %error, "Core API request failed");
        EnvError::Fetch(error.to_string())
    })?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|error| EnvError::Fetch(error.without_url().to_string()))?
        .to_vec();
    tracing::info!(url = %log_url, %status, elapsed_ms = started.elapsed().as_millis(), "add-on answered with sources");
    Ok(Arc::new(body))
}

/// An add-on that has nothing yet (or an error) may have something in a moment.
fn has_sources(body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|value| {
        value
            .get("streams")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|streams| !streams.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_source_lists_are_kept() {
        assert!(is_stream_list("https://a.example/key/stream/series/tt1:1:2.json"));
        assert!(!is_stream_list("https://a.example/key/meta/series/tt1.json"));
        assert!(!is_stream_list("https://a.example/stream/file.mkv"));
        assert!(!is_stream_list("stremio:///stream/a.json"));
    }

    #[test]
    fn empty_answers_are_asked_again() {
        assert!(has_sources(br#"{"streams":[{"url":"https://a"}]}"#));
        assert!(!has_sources(br#"{"streams":[]}"#));
        assert!(!has_sources(br#"{"err":"later"}"#));
        assert!(!has_sources(b"<html>"));
    }
}
