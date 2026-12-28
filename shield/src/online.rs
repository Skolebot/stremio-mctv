//! Whether there is an internet. Nobody looks as long as everything answers: a box that has just woken up needs a few
//! seconds to find it, and some evenings it goes away for a while.

use crate::{app::later, env};
use futures::{FutureExt, future::select_ok};
use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

static LOOKING: AtomicBool = AtomicBool::new(false);
static GONE: AtomicBool = AtomicBool::new(false);
/// So often without an answer, and it's gone. (Before that it's a hiccup, which nobody has to hear of.)
const ENOUGH: u32 = 3;

/// As far as anybody knows.
pub fn gone() -> bool {
    GONE.load(Relaxed)
}

/// Does anybody answer at all? (Any answer will do. These three are asked for other things anyway.)
pub async fn there() -> bool {
    let ask = |link: &'static str| env::client().head(env::way(link)).timeout(Duration::from_secs(7)).send().boxed();
    select_ok(["https://api.strem.io/", "https://v3-cinemeta.strem.io/manifest.json", "https://www.stremio.com/"].map(ask)).await.is_ok()
}

/// Once it's there again. (At once, if it isn't gone.)
pub async fn back() {
    while !there().await {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Somebody didn't answer. Is it only that one?
pub fn doubt() {
    if LOOKING.swap(true, Relaxed) {
        return;
    }
    env::spawn(async {
        let mut missed = 0;
        while !there().await {
            missed += 1;
            if missed == ENOUGH {
                tracing::info!("no internet");
                GONE.store(true, Relaxed);
                later(|tv| tv.internet(false));
            }
            tokio::time::sleep(Duration::from_secs(if missed < 30 { 2 } else { 15 })).await;
        }
        GONE.store(false, Relaxed);
        if missed > 0 {
            tracing::info!(missed, "the internet is back");
            later(|tv| tv.internet(true));
        } else {
            // (It is only that one, and it may well not answer the next time either.)
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
        LOOKING.store(false, Relaxed);
    });
}
