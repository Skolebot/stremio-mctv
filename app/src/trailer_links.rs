//! Looks up where a YouTube trailer really streams from, ahead of time.
//!
//! mpv can do that itself, but only once the popup is open, and starting
//! `yt-dlp` takes seconds. Here YouTube is asked itself, as its own apps ask, the
//! moment the pointer reaches a card. `yt-dlp` is there for when that changes. The
//! answer is kept, so a trailer seen before starts at once.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use tokio::sync::{OnceCell, Semaphore};

/// YouTube's own links last about six hours.
const KEPT: Duration = Duration::from_secs(3 * 60 * 60);
const PATIENCE: Duration = Duration::from_secs(15);
/// How long YouTube itself has before `yt-dlp` is asked.
const QUICK: Duration = Duration::from_secs(3);
const AT_ONCE: usize = 3;
/// One small file with sound if there is one (it opens fastest), else picture
/// and sound apart.
const FORMAT: &str = "18/b[height<=480]/bv*[height<=480][vcodec^=avc1]+ba/bv*[height<=480]+ba/b";

/// For a whole page.
const LARGE: &str = "bv*[height<=720][vcodec^=avc1]+ba/bv*[height<=720]+ba/b[height<=720]/b";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Direct {
    pub video: String,
    pub audio: Option<String>,
}

type Answer = Arc<OnceCell<Option<Direct>>>;

static ANSWERS: LazyLock<Mutex<HashMap<(String, bool), (Instant, Answer)>>> = LazyLock::new(Mutex::default);
static SLOTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(AT_ONCE));

fn is_youtube(url: &str) -> bool {
    url.starts_with("https://www.youtube.com/watch?v=")
}

fn answer(url: &str, large: bool) -> Answer {
    let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    answers.retain(|_, (since, _)| since.elapsed() < KEPT);
    answers
        .entry((url.to_owned(), large))
        .or_insert_with(|| (Instant::now(), Answer::default()))
        .1
        .clone()
}

/// What is known already, without waiting.
pub fn known(url: &str, large: bool) -> Option<Direct> {
    let answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let (since, answer) = answers.get(&(url.to_owned(), large))?;
    (since.elapsed() < KEPT)
        .then(|| answer.get().cloned().flatten())
        .flatten()
}

/// Starts looking, so that [`find`] has less to wait for.
pub fn warm(url: String) {
    if is_youtube(&url) && answer(&url, false).get().is_none() {
        tokio::spawn(async move {
            find(&url, false).await;
        });
    }
}

/// `None` for anything that isn't on YouTube or couldn't be looked up; mpv then
/// tries by itself.
pub async fn find(url: &str, large: bool) -> Option<Direct> {
    if !is_youtube(url) {
        return None;
    }
    let found = answer(url, large)
        .get_or_init(|| async {
            let _slot = SLOTS.acquire().await.ok()?;
            let started = Instant::now();
            let direct = ask(url, large).await;
            tracing::info!(
                found = direct.is_some(),
                elapsed_ms = started.elapsed().as_millis(),
                "trailer looked up"
            );
            direct
        })
        .await
        .clone();
    if found.is_none() {
        forget(url);
    }
    found
}

/// For a link that turned out not to open.
pub fn forget(url: &str) {
    ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(there, _), _| there != url);
}

async fn ask(url: &str, large: bool) -> Option<Direct> {
    let began = Instant::now();
    if let Ok(Some(direct)) = tokio::time::timeout(QUICK, crate::youtube::find(url, large)).await {
        return Some(direct);
    }
    tracing::info!(elapsed_ms = began.elapsed().as_millis(), "YouTube gave no trailer itself: asking yt-dlp");
    ask_ytdlp(url, large).await
}

async fn ask_ytdlp(url: &str, large: bool) -> Option<Direct> {
    let program = stream_server::ytdlp::player_path(crate::paths::get().streaming_server())
        .unwrap_or_else(|| PathBuf::from("yt-dlp"));
    let mut command = tokio::process::Command::new(program);
    command
        .args([
            "--ignore-config",
            "--no-playlist",
            "--no-warnings",
            "--socket-timeout",
            "8",
            "-f",
            if large { LARGE } else { FORMAT },
            "-g",
            "--",
            url,
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = tokio::time::timeout(PATIENCE, command.output())
        .await
        .ok()?
        .ok()?;
    parse(&String::from_utf8_lossy(&output.stdout))
}

fn parse(answer: &str) -> Option<Direct> {
    let mut links = answer
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("https://"));
    Some(Direct {
        video: links.next()?.to_owned(),
        audio: links.next().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_link_or_two() {
        assert_eq!(parse("\n"), None);
        assert_eq!(
            parse("https://a/v\r\nhttps://a/s\r\n"),
            Some(Direct {
                video: "https://a/v".into(),
                audio: Some("https://a/s".into())
            })
        );
        assert_eq!(parse("https://a/both\n").unwrap().audio, None);
    }
}
