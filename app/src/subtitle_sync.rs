//! Subtitles that come too early or too late are put right by themselves. Stremio does that for its supporters: its
//! subtitle add-on compares the times of all subtitles for this file, and says which fit and by how much others are off.

use crate::{AppModel, MainWindow, profiles};
use core_env::DesktopEnv;
use serde_json::{Map, Value, json};
use slint::ComponentHandle;
use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}},
    time::Duration,
};
use stremio_core::{models::common::Loadable, runtime::Runtime, types::resource::Subtitles};

type App = Arc<Runtime<DesktopEnv, AppModel>>;

const ADDON: &str = "org.stremio.opensubtitlesv3";
const KEPT: &str = "subtitle-sync";
/// More than this isn't the same film.
const MOST: i64 = 30_000;

static APP: OnceLock<App> = OnceLock::new();
static WANTED: AtomicBool = AtomicBool::new(true);

#[derive(Default)]
struct State {
    /// The subtitles that were looked at last: they're asked about once.
    asked: String,
    /// What we chose ourselves, and by how much it is to be moved.
    chosen: Option<(String, i64)>,
    /// Those that were compared with the film's own; and that's still going on.
    own: String,
    busy: bool,
    /// By how much we have moved those that are on.
    moved: i64,
    turn: u64,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Mutex::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn setup(ui: &MainWindow, runtime: &App) {
    let _ = APP.set(runtime.clone());
    ui.set_subtitle_sync(true);
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let Ok(local) = profiles::active_profile_id().await else { return };
        if profiles::setting(&local, KEPT).await.ok().flatten().as_deref() == Some("false") {
            WANTED.store(false, Relaxed);
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_subtitle_sync(false));
        }
    });
    let weak = ui.as_weak();
    ui.on_subtitle_sync_changed(move |on| {
        WANTED.store(on, Relaxed);
        if let Some(ui) = weak.upgrade() {
            ui.set_subtitle_sync(on);
        }
        tokio::spawn(async move {
            if let Ok(local) = profiles::active_profile_id().await {
                let _ = profiles::set_setting(&local, KEPT, if on { "true" } else { "false" }).await;
            }
        });
    });
}

/// Whether the account has it.
pub fn supporter(runtime: &App) -> bool {
    runtime.model().is_ok_and(|model| model.ctx.profile.auth.as_ref().and_then(|auth| auth.user.premium_expire).is_some_and(|until| until > chrono::Utc::now()))
}

/// Something else plays.
pub fn restart() {
    let mut state = state();
    *state = State { turn: state.turn + 1, ..State::default() };
}

/// Compares the subtitles that are on with those inside the film.
fn match_own(ui: &MainWindow, from: &str) {
    let turn = state().turn;
    let (weak, from) = (ui.as_weak(), from.to_owned());
    tokio::spawn(async move {
        let found = crate::subtitle_match::compare(&from).await;
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if state().turn != turn || state().own != from {
                return;
            }
            state().busy = false;
            let Some(fit) = found else { return };
            // (Moved by hand while it was looked at.)
            if (ui.get_player_subtitle_delay_seconds() * 1000.).round() as i64 != state().moved {
                return;
            }
            {
                let mut state = state();
                state.asked = from;
                state.moved = fit.delay;
            }
            ui.invoke_player_stretch_subtitles(fit.speed as f32);
            ui.invoke_player_sync_subtitles(fit.delay as f32);
            if fit.delay.abs() >= 150 || (fit.speed - 1.0).abs() > 1e-4 {
                ui.set_player_status_message("Subtitles Synced".into());
            }
        });
    });
}

#[derive(Debug, PartialEq)]
struct Match {
    /// Which of the subtitles.
    id: String,
    /// Milliseconds.
    offset: i64,
}

/// What to do with the subtitles that are on: they fit already, they fit when they're moved, or others in their language do.
fn choose(answer: &Value, own: &Subtitles, all: &[Subtitles]) -> Option<Match> {
    let said = |id: &str| {
        let line = answer["subtitles"].as_array()?.iter().find(|line| line["id"].as_str() == Some(id))?;
        let (group, offset) = (line["subGroup"].as_i64(), line["subGroupOffset"].as_i64());
        match (group, offset) {
            (_, Some(offset)) if offset.abs() <= MOST => Some(offset),
            (Some(0), None) => Some(0),
            _ => None,
        }
    };
    let own_offset = said(&own.id);
    if let Some(offset) = own_offset {
        return Some(Match { id: own.id.clone(), offset });
    }
    let others = || all.iter().filter(|other| other.lang == own.lang && other.id != own.id).filter_map(|other| Some(Match { id: other.id.clone(), offset: said(&other.id)? }));
    others().find(|other| other.offset == 0).or_else(|| others().next())
}

/// The subtitles that are on now, by where they came from, and how long the film is.
pub fn on(ui: &MainWindow, from: Option<&str>, duration: f64) {
    let Some(from) = from else { return };
    let Some(runtime) = APP.get() else { return };
    if !WANTED.load(Relaxed) || duration <= 0. || state().asked == from {
        return;
    }
    // (Whoever moved them by hand knows best.)
    let delay = (ui.get_player_subtitle_delay_seconds() * 1000.).round() as i64;
    if delay != state().moved {
        return;
    }
    // The film's own subtitles say when somebody speaks. Without them it's up to Stremio.
    if state().own != from {
        if crate::subtitle_match::ready().is_some() {
            // (What was right for others isn't for these.)
            if state().moved != 0 {
                state().moved = 0;
                ui.invoke_player_sync_subtitles(0.);
            }
            ui.invoke_player_stretch_subtitles(1.);
        }
        match crate::subtitle_match::ready() {
            None => return,
            Some(false) => from.clone_into(&mut state().own),
            Some(true) => {
                from.clone_into(&mut state().own);
                state().busy = true;
                match_own(ui, from);
            }
        }
    }
    if state().busy || !supporter(runtime) {
        return;
    }
    if delay != 0 {
        // Those before were moved, these aren't to be.
        state().moved = 0;
        ui.invoke_player_stretch_subtitles(1.);
        ui.invoke_player_sync_subtitles(0.);
    }
    let turn = {
        let mut state = state();
        if let Some((link, offset)) = state.chosen.take_if(|(link, _)| link == from) {
            state.asked = link;
            state.moved = offset;
            drop(state);
            ui.invoke_player_sync_subtitles(offset as f32);
            return;
        }
        from.clone_into(&mut state.asked);
        state.turn += 1;
        state.turn
    };
    let Some((base, path, own, all, key)) = (|| {
        let model = runtime.model().ok()?;
        let addon = model.ctx.profile.addons.iter().find(|addon| addon.manifest.id == ADDON && addon.flags.official)?;
        let resource = model.player.subtitles.iter().find(|resource| resource.request.base == addon.transport_url)?;
        let Some(Loadable::Ready(all)) = &resource.content else { return None };
        let own = all.iter().find(|subtitles| subtitles.url.as_str() == from)?;
        Some((addon.transport_url.clone(), resource.request.path.clone(), own.clone(), all.clone(), model.ctx.profile.auth.as_ref()?.key.to_string()))
    })() else {
        return;
    };
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let answer = async {
            let token = crate::stremio_profiles::supporter_token(&key).await?;
            let mut extra: Map<String, Value> = path.extra.iter().map(|extra| (extra.name.clone(), Value::from(extra.value.clone()))).collect();
            extra.remove("authKey");
            for (name, value) in [
                ("autoSync", "true".to_owned()),
                ("populateGroupsUpToSeconds", "5".to_owned()),
                ("videoDurationMs", ((duration * 1000.) as u64).to_string()),
                ("subtitlesLanguage", own.lang.to_ascii_lowercase()),
                ("supporterToken", token),
            ] {
                extra.insert(name.to_owned(), value.into());
            }
            let link = base.join("subsync").map_err(|error| error.to_string())?;
            let client = reqwest::Client::builder().timeout(Duration::from_secs(45)).build().map_err(|error| error.to_string())?;
            let answer = client.post(link).json(&json!({"type": path.r#type, "id": path.id, "extra": extra})).send().await.and_then(reqwest::Response::error_for_status);
            answer.map_err(|error| error.without_url().to_string())?.json::<Value>().await.map_err(|error| error.without_url().to_string())
        }
        .await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(why) => {
                tracing::warn!(%why, "the subtitles couldn't be compared");
                return;
            }
        };
        let found = choose(&answer, &own, &all);
        tracing::info!(found = found.is_some(), other = found.as_ref().is_some_and(|found| found.id != own.id), offset = found.as_ref().map_or(0, |found| found.offset), "subtitles compared");
        let Some(found) = found else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if state().turn != turn {
                return;
            }
            if found.id == own.id {
                if found.offset != 0 {
                    state().moved = found.offset;
                    ui.invoke_player_sync_subtitles(found.offset as f32);
                }
            } else if let Some(other) = all.iter().find(|other| other.id == found.id) {
                state().chosen = Some((other.url.to_string(), found.offset));
                ui.invoke_player_choose_subtitles(other.url.as_str().into());
            }
            if found.offset != 0 || found.id != own.id {
                ui.set_player_status_message("Subtitles Synced".into());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subtitles(id: &str, lang: &str) -> Subtitles {
        serde_json::from_value(json!({"id": id, "lang": lang, "url": format!("https://x/{id}")})).unwrap()
    }

    #[test]
    fn the_ones_that_fit_are_found() {
        let all = [subtitles("1", "eng"), subtitles("2", "eng"), subtitles("3", "dan"), subtitles("4", "eng")];
        let of = |lines: Value| choose(&json!({"subtitles": lines}), &all[0], &all).map(|found| (found.id, found.offset));
        assert_eq!(of(json!([{"id": "1", "subGroup": 0}])), Some(("1".into(), 0)));
        assert_eq!(of(json!([{"id": "1", "subGroup": 2, "subGroupOffset": -1250}, {"id": "2", "subGroup": 0}])), Some(("1".into(), -1250)));
        // These don't fit at all: others in the same language, those that need no moving first.
        assert_eq!(of(json!([{"id": "2", "subGroup": 3, "subGroupOffset": 500}, {"id": "3", "subGroup": 0}, {"id": "4", "subGroup": 0}])), Some(("4".into(), 0)));
        assert_eq!(of(json!([{"id": "1", "subGroup": 5}, {"id": "3", "subGroup": 0}])), None);
        assert_eq!(of(json!([{"id": "1", "subGroup": 5, "subGroupOffset": 90000}])), None);
        assert_eq!(choose(&Value::Null, &all[0], &all), None);
    }
}
