//! What the player remembers of how somebody watches: the sound and subtitles chosen for a show,
//! and how many episodes went by without anybody touching anything.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError, atomic::{AtomicU32, Ordering}},
};

use serde::{Deserialize, Serialize};

use crate::profiles;

const PLACE: &str = "show-tracks";
/// More shows than anybody follows; the ones not touched for longest go first.
const MOST: usize = 400;
/// So many episodes by themselves, and the next one waits for a word.
const ALONE: u32 = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// The language of the sound.
    pub audio: Option<String>,
    /// The language of the subtitles; empty for none.
    pub subtitles: Option<String>,
    at: i64,
}

#[derive(Default)]
struct Kept {
    /// Whose they are.
    who: String,
    shows: HashMap<String, Choice>,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);
static ALONE_FOR: AtomicU32 = AtomicU32::new(0);

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was kept for whoever this is.
pub async fn load(who: &str) {
    let place = format!("{PLACE}:{who}");
    let text = match profiles::active_profile_id().await {
        Ok(local) => profiles::setting(&local, &place).await.ok().flatten(),
        Err(_) => None,
    };
    let shows = text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    *kept() = Kept { who: who.to_owned(), shows };
}

pub fn of(show: &str) -> Option<Choice> {
    kept().shows.get(show).cloned()
}

/// Somebody chose for this show.
pub fn chose(show: &str, change: impl FnOnce(&mut Choice)) {
    let (place, text) = {
        let mut kept = kept();
        let choice = kept.shows.entry(show.to_owned()).or_default();
        change(choice);
        choice.at = chrono::Utc::now().timestamp();
        while kept.shows.len() > MOST {
            let Some(oldest) = kept.shows.iter().min_by_key(|(_, choice)| choice.at).map(|(show, _)| show.clone())
            else {
                break;
            };
            kept.shows.remove(&oldest);
        }
        let Ok(text) = serde_json::to_string(&kept.shows) else { return };
        (format!("{PLACE}:{}", kept.who), text)
    };
    tokio::spawn(async move {
        if let Ok(local) = profiles::active_profile_id().await
            && let Err(error) = profiles::set_setting(&local, &place, &text).await
        {
            tracing::warn!(%error, "could not keep the sound and subtitles of a show");
        }
    });
}

/// Somebody is there.
pub fn awake() {
    ALONE_FOR.store(0, Ordering::Relaxed);
}

/// An episode went over into the next by itself. True when it's time to ask.
pub fn went_on() -> bool {
    let so_many = ALONE_FOR.fetch_add(1, Ordering::Relaxed) + 1;
    if so_many >= ALONE {
        awake();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_after_three_episodes_alone() {
        awake();
        assert_eq!([went_on(), went_on(), went_on(), went_on()], [false, false, true, false]);
        awake();
        assert!(!went_on());
    }
}
