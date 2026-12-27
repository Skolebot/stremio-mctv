//! Reads small parts of a film for the timeline's pictures.
//!
//! One client for all of them: the connection stays open between two pictures, so that a
//! picture costs one question and its answer, not a new connection each time.

use std::{
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Result, bail, ensure};
use playback_mpv::Fetch;
use reqwest::{Client, StatusCode, header};

const PATIENCE: Duration = Duration::from_secs(12);

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .user_agent("libmpv")
        // (MPV itself doesn't look at certificates either: what plays has pictures.)
        .danger_accept_invalid_certs(true)
        .connect_timeout(Duration::from_secs(6))
        .timeout(PATIENCE)
        .pool_max_idle_per_host(3)
        .build()
        .unwrap_or_default()
});

/// Where the last link led in the end, so that only the first question goes the long way.
static LED_TO: LazyLock<Mutex<Option<(String, String)>>> = LazyLock::new(Mutex::default);

pub fn fetch(runtime: tokio::runtime::Handle) -> Fetch {
    Fetch(std::sync::Arc::new(move |link: &str, headers: &[String], from, length| {
        // (Never the link itself in a message: it can hold a key.)
        runtime
            .block_on(read(link, headers, from, length))
            .map_err(|error| match error.downcast::<reqwest::Error>() {
                Ok(error) => error.without_url().to_string(),
                Err(error) => error.to_string(),
            })
    }))
}

/// Whether the first part of a film comes.
pub async fn begins(link: &str) -> bool {
    ask(link, link, &[], 0, 64 * 1024).await.is_ok_and(|part| part.len() > 4096)
}

async fn read(link: &str, headers: &[String], from: u64, length: u64) -> Result<Vec<u8>> {
    let known = LED_TO
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|(asked, _)| asked == link)
        .map(|(_, led_to)| led_to.clone());
    if let Some(known) = known.filter(|known| known != link) {
        if let Ok(part) = ask(link, &known, headers, from, length).await {
            return Ok(part);
        }
        *LED_TO.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    ask(link, link, headers, from, length).await
}

async fn ask(link: &str, to: &str, headers: &[String], from: u64, length: u64) -> Result<Vec<u8>> {
    ensure!(length > 0, "nothing to read");
    let mut request = CLIENT.get(to).header(header::ACCEPT_ENCODING, "identity");
    for line in headers {
        if let Some((name, value)) = line.split_once(": ") {
            request = request.header(name, value);
        }
    }
    let mut answer = request
        .header(header::RANGE, format!("bytes={from}-{}", from.saturating_add(length - 1)))
        .send()
        .await?;
    match answer.status() {
        StatusCode::PARTIAL_CONTENT => {}
        // Past the end.
        StatusCode::RANGE_NOT_SATISFIABLE => return Ok(Vec::new()),
        StatusCode::OK if from == 0 => {}
        StatusCode::OK => bail!("the server only gives whole films"),
        other => bail!("the server said {}", other.as_u16()),
    }
    *LED_TO.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((link.to_owned(), answer.url().to_string()));
    let most = usize::try_from(length)?;
    let mut part = Vec::with_capacity(most.min(4 << 20));
    while part.len() < most {
        let Some(piece) = answer.chunk().await? else { break };
        part.extend_from_slice(&piece[..piece.len().min(most - part.len())]);
    }
    Ok(part)
}
