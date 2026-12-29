//! More than one channel at once: the first is the player's own, each other one has a small player of its own.

use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use playback_mpv::{PreviewConfig, PreviewEvent, PreviewRuntime, PreviewSource};
use slint::{ComponentHandle, Model, ModelRc, SharedPixelBuffer, VecModel};
use stremio_core::types::resource::{Stream, StreamSource};

use crate::{LiveCell, MainWindow};

/// Beside the first.
const MOST: usize = 3;

struct Extra {
    /// Its own number: the same channel can come twice after another.
    turn: u64,
    player: Option<PreviewRuntime>,
    /// The channel's sources: the first is the one that plays, the others wait for it to fail.
    urls: VecDeque<String>,
    /// When it was last called again.
    again: Option<Instant>,
}

thread_local! { static EXTRAS: RefCell<Vec<Extra>> = const { RefCell::new(Vec::new()) }; }

thread_local! { static PEEK: RefCell<(u64, Option<PreviewRuntime>)> = const { RefCell::new((0, None)) }; }

/// There are several now.
pub fn on(ui: &MainWindow) -> bool {
    ui.global::<crate::Live>().get_cells().row_count() > 0
}

fn cells(ui: &MainWindow) -> Vec<LiveCell> {
    ui.global::<crate::Live>().get_cells().iter().collect()
}

fn put(ui: &MainWindow, cells: Vec<LiveCell>) {
    ui.global::<crate::Live>().set_cells(ModelRc::new(VecModel::from(cells)));
}

fn change(ui: &MainWindow, turn: u64, with: impl FnOnce(&mut LiveCell)) {
    let Some(at) = EXTRAS.with_borrow(|extras| extras.iter().position(|extra| extra.turn == turn)) else { return };
    let cells = ui.global::<crate::Live>().get_cells();
    if let Some(mut cell) = cells.row_data(at) {
        with(&mut cell);
        cells.set_row_data(at, cell);
    }
}

/// Another channel beside those that are there.
pub fn add(ui: &MainWindow, base: String, id: &str, kind: &str, name: &str) {
    let mut all = cells(ui);
    if all.len() >= MOST || all.iter().any(|cell| cell.id == id) {
        return;
    }
    static TURN: AtomicU64 = AtomicU64::new(1);
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    EXTRAS.with_borrow_mut(|extras| extras.push(Extra { turn, player: None, urls: VecDeque::new(), again: None }));
    all.push(LiveCell { id: id.into(), kind: kind.into(), name: name.into(), ..Default::default() });
    put(ui, all);
    let link = format!("{base}/stream/{kind}/{}.json", super::live::part(id));
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let urls = ask(&link).await;
        let _ = weak.upgrade_in_event_loop(move |ui| match urls.front().cloned().and_then(|url| start(&ui, turn, url)) {
            Some(player) => {
                let mut player = Some(player);
                EXTRAS.with_borrow_mut(|extras| {
                    if let Some(extra) = extras.iter_mut().find(|extra| extra.turn == turn) {
                        extra.player = player.take();
                        extra.urls = urls;
                    }
                });
                // (Closed in the meantime.)
                end(player);
            }
            None => change(&ui, turn, |cell| cell.failed = true),
        });
    });
}

/// What a channel shows, in the banner of the Watch page: large, and without sound.
pub fn peek(ui: &MainWindow, base: String, id: &str, kind: &str) {
    peek_over(ui);
    let fits = |ui: &MainWindow| ui.get_active_tab() == super::live::PAGE && !ui.get_show_player() && !ui.get_show_details() && !ui.get_live_corner();
    if !fits(ui) {
        return;
    }
    let turn = PEEK.with_borrow(|(turn, _)| *turn);
    let link = format!("{base}/stream/{kind}/{}.json", super::live::part(id));
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let Some(url) = ask(&link).await.pop_front() else { return };
        let _ = weak.clone().upgrade_in_event_loop(move |ui| {
            if PEEK.with_borrow(|(now, _)| *now != turn) || !fits(&ui) {
                return;
            }
            let shown = Arc::new(AtomicBool::new(true));
            let player = PreviewRuntime::start(PreviewConfig { hardware_decoding: true, frame_interval: Duration::from_millis(33), ..PreviewConfig::default() }, move |event| {
                let PreviewEvent::Frame(frame) = event else { return };
                if !shown.swap(false, Ordering::AcqRel) {
                    return;
                }
                let shown = shown.clone();
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    shown.store(true, Ordering::Release);
                    if PEEK.with_borrow(|(now, _)| *now != turn) {
                        return;
                    }
                    // (Somewhere else now: it ends by itself.)
                    if !fits(&ui) {
                        return peek_over(&ui);
                    }
                    let live = ui.global::<crate::Live>();
                    live.set_peek_frame(slint::Image::from_rgba8(SharedPixelBuffer::clone_from_slice(frame.rgba.as_ref(), frame.width, frame.height)));
                    live.set_peek_showing(true);
                });
            });
            let Ok(player) = player else { return };
            let started = player.controller().play(source(turn, url, true)).is_ok();
            let old = PEEK.with_borrow_mut(|(_, there)| there.replace(player));
            end(old);
            if !started {
                peek_over(&ui);
            }
        });
    });
}

pub fn peek_over(ui: &MainWindow) {
    let gone = PEEK.with_borrow_mut(|(turn, player)| {
        *turn = turn.wrapping_add(1);
        player.take()
    });
    end(gone);
    ui.global::<crate::Live>().set_peek_showing(false);
}

/// The channel's sources that are plain addresses.
async fn ask(link: &str) -> VecDeque<String> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build().unwrap_or_default());
    let asked = async { client.get(link).send().await?.json::<serde_json::Value>().await };
    asked.await.map(|answer| plain(&answer)).unwrap_or_default()
}

fn plain(answer: &serde_json::Value) -> VecDeque<String> {
    let streams = answer["streams"].as_array().into_iter().flatten().filter_map(|stream| serde_json::from_value::<Stream>(stream.clone()).ok());
    streams
        .filter_map(|stream| match stream.source {
            StreamSource::Url { url } if matches!(url.scheme(), "http" | "https") => Some(url.to_string()),
            _ => None,
        })
        .collect()
}

fn start(ui: &MainWindow, turn: u64, url: String) -> Option<PreviewRuntime> {
    let config = PreviewConfig { hardware_decoding: true, cut_bars: false, frame_interval: Duration::from_millis(33), ..PreviewConfig::default() };
    let weak = ui.as_weak();
    // (A picture that isn't shown yet: the next one waits for it, so that they never pile up.)
    let shown = Arc::new(AtomicBool::new(true));
    let player = PreviewRuntime::start(config, move |event| match event {
        PreviewEvent::Frame(frame) => {
            if !shown.swap(false, Ordering::AcqRel) {
                return;
            }
            let shown = shown.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let picture = SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(frame.rgba.as_ref(), frame.width, frame.height);
                change(&ui, turn, |cell| cell.frame = slint::Image::from_rgba8(picture));
                shown.store(true, Ordering::Release);
            });
        }
        // (A channel has no end: when the line drops, it is called again.)
        PreviewEvent::Finished { .. } => {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if !call_again(&ui, turn, true) {
                    change(&ui, turn, |cell| cell.failed = true);
                }
            });
        }
        PreviewEvent::Unavailable { .. } => {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if !call_again(&ui, turn, false) {
                    change(&ui, turn, |cell| cell.failed = true);
                }
            });
        }
        _ => {}
    })
    .inspect_err(|error| tracing::warn!(%error, "no player for another channel"))
    .ok()?;
    let controller = player.controller();
    let _ = controller.set_volume(volume_of(ui));
    controller.play(source(turn, url, true)).ok()?;
    Some(player)
}

fn source(turn: u64, url: String, muted: bool) -> PreviewSource {
    PreviewSource { generation: turn, url, audio_url: None, start_seconds: 0.0, muted, large: true }
}

/// The same source once more, if it came before (`same`) and not only just now; else the next one, as long as there is one.
fn call_again(ui: &MainWindow, turn: u64, same: bool) -> bool {
    let heard = ui.global::<crate::Live>().get_heard();
    EXTRAS.with_borrow_mut(|extras| {
        let Some((at, extra)) = extras.iter_mut().enumerate().find(|(_, extra)| extra.turn == turn) else { return false };
        let worth = same && super::live::once_more(extra.again.map(|last| last.elapsed()), extra.urls.len() < 2);
        extra.again = Some(Instant::now());
        if !worth {
            extra.urls.pop_front();
        }
        let (Some(player), Some(url)) = (&extra.player, extra.urls.front()) else { return false };
        player.controller().play(source(turn, url.clone(), heard != at as i32 + 1)).is_ok()
    })
}

fn volume_of(ui: &MainWindow) -> f64 {
    f64::from(ui.get_player_volume()).clamp(0.0, 2.0) * 100.0
}

/// (It may take a moment to stop: not on the window's own thread.)
fn end(player: Option<PreviewRuntime>) {
    if let Some(player) = player {
        std::thread::spawn(move || drop(player));
    }
}

/// Whose sound is heard: 0 is the player's own.
pub fn hear(ui: &MainWindow, which: usize) {
    let which = which.min(cells(ui).len());
    ui.global::<crate::Live>().set_heard(which as i32);
    EXTRAS.with_borrow(|extras| {
        for (at, extra) in extras.iter().enumerate() {
            if let Some(player) = &extra.player {
                let _ = player.controller().set_muted(at + 1 != which);
            }
        }
    });
    // (While there are several it follows what is heard.)
    ui.invoke_player_toggle_mute();
}

/// The volume was turned. Returns whether it is another one's than the player's own that is heard.
pub fn volume(ui: &MainWindow) -> bool {
    if !on(ui) {
        return false;
    }
    EXTRAS.with_borrow(|extras| {
        for extra in extras {
            if let Some(player) = &extra.player {
                let _ = player.controller().set_volume(volume_of(ui));
            }
        }
    });
    ui.global::<crate::Live>().get_heard() > 0
}

/// One of the others goes.
pub fn remove(ui: &MainWindow, at: usize) {
    let mut all = cells(ui);
    if at >= all.len() {
        return;
    }
    let heard = ui.global::<crate::Live>().get_heard() as usize;
    all.remove(at);
    let gone = EXTRAS.with_borrow_mut(|extras| extras.remove(at));
    end(gone.player);
    put(ui, all);
    match heard {
        heard if heard == at + 1 => hear(ui, 0),
        heard if heard > at + 1 => ui.global::<crate::Live>().set_heard(heard as i32 - 1),
        _ => {}
    }
}

/// Only the player's own is left.
pub fn clear(ui: &MainWindow) {
    if !on(ui) {
        return;
    }
    if ui.global::<crate::Live>().get_heard() > 0 {
        hear(ui, 0);
    }
    put(ui, Vec::new());
    for extra in EXTRAS.take() {
        end(extra.player);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn plain_addresses_are_taken_in_their_order() {
        let answer = serde_json::json!({"streams": [
            {"externalUrl": "https://example.com/page"},
            {"infoHash": "0123456789012345678901234567890123456789"},
            {"url": "https://example.com/live.m3u8", "name": "HD"},
            {"url": "https://example.com/other.m3u8"},
        ]});
        assert_eq!(super::plain(&answer), ["https://example.com/live.m3u8", "https://example.com/other.m3u8"]);
        assert!(super::plain(&serde_json::json!({"streams": []})).is_empty());
    }
}
