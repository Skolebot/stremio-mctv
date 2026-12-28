//! A channel's own page: what is on now and what comes after it, and a picture for that. The programmes are the add-on's,
//! and so are the pictures where it has them. Else Cinemeta may know the programme by its name. The channel's sign is
//! never blown up: without a picture the page takes its colour.

use crate::live_guide::{Channel, Show, channels, clock, is_sport, part, remaining};
use crate::{AirShow, MainWindow, OnAir, friend_ratings as sites, image_cache};
use chrono::{DateTime, Local, Utc};
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

const MOST_COMING: usize = 12;
/// Shorter than this it's no film.
const FILM: i64 = 75;

#[derive(Default)]
struct Open {
    id: String,
    kind: String,
    logo: String,
    /// The add-on that has its page.
    base: String,
    shows: Vec<Show>,
    asked: Option<Instant>,
    tint: Option<[u8; 3]>,
}

fn open() -> MutexGuard<'static, Open> {
    static OPEN: OnceLock<Mutex<Open>> = OnceLock::new();
    OPEN.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// Pictures found by a programme's name; empty: none.
fn found() -> MutexGuard<'static, HashMap<String, String>> {
    static FOUND: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    FOUND.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().unwrap_or_default())
}

/// The page of a channel is shown, or more of it is known. `base` is the add-on's address once it has answered.
pub fn opened(ui: &MainWindow, id: &str, kind: &str, logo: &str, base: Option<&str>) {
    {
        let mut open = open();
        if open.id != id {
            *open = Open { id: id.to_owned(), kind: kind.to_owned(), shows: super::live::shows_of(id), ..Default::default() };
        }
        if !logo.is_empty() && open.logo != logo {
            logo.clone_into(&mut open.logo);
            colour(ui.as_weak(), id.to_owned(), logo.to_owned());
        }
        if let Some(base) = base.map(|base| base.trim_end_matches("/manifest.json")) {
            base.clone_into(&mut open.base);
        }
    }
    ask(ui);
    show(ui);
}

/// Another title's page.
pub fn left(ui: &MainWindow) {
    if !open().id.is_empty() {
        *open() = Open::default();
        ui.global::<OnAir>().set_id(Default::default());
    }
}

fn on_now(shows: &[Show], now: DateTime<Utc>) -> Option<&Show> {
    shows.iter().find(|show| show.from <= now && show.to > now)
}

/// The add-on is asked for the programmes, and again when they have run out.
fn ask(ui: &MainWindow) {
    let (id, link) = {
        let mut open = open();
        let enough = open.shows.iter().filter(|show| show.to > Utc::now()).count() > 2;
        if open.base.is_empty() || open.asked.is_some_and(|asked| enough || asked.elapsed() < Duration::from_secs(600)) {
            return;
        }
        open.asked = Some(Instant::now());
        (open.id.clone(), format!("{}/meta/{}/{}.json", open.base, part(&open.kind), part(&open.id)))
    };
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let answer = async { client().get(link).send().await?.error_for_status()?.json::<Value>().await };
        let Ok(mut answer) = answer.await.map_err(|error| tracing::info!(error = %error.without_url(), "no programme for this channel")) else { return };
        let list = serde_json::json!({ "metas": [answer["meta"].take()] });
        let shows = channels(&list, "tv").into_iter().next().map(|channel: Channel| channel.shows).unwrap_or_default();
        tracing::info!(programmes = shows.len(), "a channel's programmes");
        {
            let mut open = open();
            if open.id != id || shows.is_empty() {
                return;
            }
            open.shows = shows;
        }
        let _ = weak.upgrade_in_event_loop(|ui| show(&ui));
    });
}

/// A name as it can be compared, without what guides add to it.
fn plain(title: &str) -> String {
    let title = title.split(['(', '[']).next().unwrap_or_default();
    title.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Only for what can be known by its name: not matches and news, which are called like many other things.
fn searchable(show: &Show) -> Option<String> {
    let about = |words: &[&str]| show.genres.iter().any(|genre| words.iter().any(|word| genre.to_lowercase().contains(word)));
    let title = plain(&show.title);
    ((show.picture.is_empty() || squarish(&show.picture)) && !is_sport(&show.genres) && !about(&["news", "nyheder", "weather", "vejr"]) && title.chars().count() > 3).then_some(title)
}

/// The number of the one that is called exactly so. The first is the best known.
fn called(answer: &Value, title: &str) -> Option<String> {
    answer["metas"].as_array()?.iter().find(|meta| plain(meta["name"].as_str().unwrap_or_default()) == title).and_then(|meta| meta["id"].as_str()).map(str::to_owned)
}

async fn look_up(title: &str, minutes: i64) -> Result<String, reqwest::Error> {
    // (A long one is a film before it is an episode, a short one is never a film.)
    for kind in if minutes >= FILM { &["movie", "series"][..] } else { &["series"] } {
        let link = format!("{}/catalog/{kind}/top/search={}.json", sites::at("https://v3-cinemeta.strem.io"), sites::encoded(title));
        let answer = client().get(link).send().await?.error_for_status()?.json::<Value>().await?;
        if let Some(picture) = called(&answer, title).and_then(|id| super::board::metahub_picture("background", &id)) {
            return Ok(picture);
        }
    }
    Ok(String::new())
}

/// Whether the address asks for a picture that is about as high as wide: a cover, no picture for a whole window.
pub fn squarish(link: &str) -> bool {
    let size = |name: &str| link.split_once('?')?.1.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('=')?.parse::<f32>().ok());
    matches!((size("w"), size("h")), (Some(w), Some(h)) if w < h * 1.3)
}

pub fn picture_of(show: &Show) -> String {
    let wide = searchable(show).and_then(|title| found().get(&title).cloned()).filter(|picture| !picture.is_empty());
    wide.unwrap_or_else(|| show.picture.clone())
}

/// Pictures for those that came without one, one after the other.
pub fn find(ui: &MainWindow, shows: &[Show]) {
    static BUSY: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    if !crate::config::load_config().find_tv_pictures {
        return;
    }
    let busy = || BUSY.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner);
    let missing: Vec<(String, i64)> = shows
        .iter()
        .filter_map(|show| Some((searchable(show)?, (show.to - show.from).num_minutes())))
        .filter(|(title, _)| !found().contains_key(title) && busy().insert(title.clone()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let weak = ui.as_weak();
    tokio::spawn(async move {
        for (title, minutes) in missing {
            let answer = look_up(&title, minutes).await;
            busy().remove(&title);
            let Ok(picture) = answer.inspect_err(|error| tracing::debug!(status = ?error.status(), "no picture for a programme")) else { continue };
            let some = !picture.is_empty();
            found().insert(title, picture);
            if some {
                let _ = weak.upgrade_in_event_loop(|ui| {
                    show(&ui);
                    super::live::refresh(&ui);
                });
            }
        }
    });
}

/// The programmes of the channel whose page is open.
pub fn shows_of(id: &str) -> Vec<Show> {
    let open = open();
    if open.id == id { open.shows.clone() } else { Vec::new() }
}

/// The picture behind the page: of what is on now.
pub fn backdrop(id: &str) -> Option<String> {
    let open = open();
    (open.id == id).then(|| on_now(&open.shows, Utc::now()).map(picture_of)).flatten().filter(|picture| !picture.is_empty())
}

/// The colour that a sign has, dark enough for white words on it. None if it's only black and white.
fn tint_of(rgba: &[u8]) -> Option<[u8; 3]> {
    let (mut sum, mut weight) = ([0f32; 3], 0f32);
    let mut seen = 0f32;
    for pixel in rgba.chunks_exact(4) {
        let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(|c| f32::from(c) / 255.);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        seen += a;
        let much = a * (most - least) * most;
        for (sum, c) in sum.iter_mut().zip([r, g, b]) {
            *sum += c * much;
        }
        weight += much;
    }
    if weight < seen * 0.04 || weight <= 0. {
        return None;
    }
    let [r, g, b] = sum.map(|c| c / weight);
    let light = 0.3 * r + 0.59 * g + 0.11 * b;
    let dim = (0.24 / light.max(0.01)).min(0.72);
    Some([r, g, b].map(|c| (c * dim * 255.).clamp(0., 255.) as u8))
}

fn colour(weak: slint::Weak<MainWindow>, id: String, logo: String) {
    tokio::spawn(async move {
        let Some(picture) = image_cache::picture(&logo).await else { return };
        let tint = tint_of(picture.as_bytes());
        {
            let mut open = open();
            if open.id != id {
                return;
            }
            open.tint = tint;
        }
        let _ = weak.upgrade_in_event_loop(|ui| show(&ui));
    });
}

/// Half a minute has gone by.
pub fn tick(ui: &MainWindow) {
    if !open().id.is_empty() {
        ask(ui);
        show(ui);
    }
}

pub fn show(ui: &MainWindow) {
    let now = Utc::now();
    let (id, on, coming, tint) = {
        let open = open();
        let coming: Vec<Show> = open.shows.iter().filter(|show| show.from > now).take(MOST_COMING).cloned().collect();
        (open.id.clone(), on_now(&open.shows, now).cloned(), coming, open.tint)
    };
    if id.is_empty() {
        return;
    }
    let air = ui.global::<OnAir>();
    air.set_id(id.as_str().into());
    let [r, g, b] = tint.unwrap_or([52, 54, 60]);
    air.set_tint(slint::Color::from_rgb_u8(r, g, b));
    if let Some(show) = &on {
        air.set_title(show.title.as_str().into());
        air.set_text(show.text.as_str().into());
        air.set_note(format!("{} – {}  ·  {}", clock(show.from), clock(show.to), remaining((show.to - now).num_minutes())).into());
        air.set_part((now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32);
    } else {
        air.set_title(Default::default());
        air.set_text(Default::default());
        air.set_note(Default::default());
        air.set_part(0.);
    }
    let today = Local::now().date_naive();
    let cards: Vec<AirShow> = coming
        .iter()
        .map(|show| {
            let picture = picture_of(show);
            let day = show.from.with_timezone(&Local);
            AirShow {
                title: show.title.as_str().into(),
                time: if day.date_naive() == today { clock(show.from) } else { day.format("%a %H:%M").to_string() }.into(),
                begins: show.from.to_rfc3339().into(),
                reminded: crate::live_kept::is_reminded(&id, show.from),
                picture: image_cache::wanted(image_cache::Size::Wide, &picture),
                picture_url: picture.into(),
            }
        })
        .collect();
    let old = air.get_coming();
    if old.row_count() == cards.len() {
        for (i, card) in cards.into_iter().enumerate() {
            if old.row_data(i).as_ref() != Some(&card) {
                old.set_row_data(i, card);
            }
        }
    } else {
        air.set_coming(ModelRc::new(VecModel::from(cards)));
    }
    let shows: Vec<Show> = on.into_iter().chain(coming.into_iter().take(8)).collect();
    if let Some(picture) = shows.first().map(picture_of).filter(|picture| !picture.is_empty() && ui.get_detail_background_url() != picture.as_str()) {
        super::details::put_background(ui, &picture);
    }
    find(ui, &shows);
}

/// Pictures that have come.
pub fn patch(ui: &MainWindow, wide: &HashMap<&str, slint::Image>) -> usize {
    let coming = ui.global::<OnAir>().get_coming();
    let mut updated = 0;
    for i in 0..coming.row_count() {
        let Some(mut card) = coming.row_data(i) else { continue };
        if let Some(picture) = wide.get(card.picture_url.as_str()) {
            card.picture = picture.clone();
            coming.set_row_data(i, card);
            updated += 1;
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(title: &str, genre: &str, picture: &str) -> Show {
        let from = Utc::now();
        Show { id: String::new(), title: title.into(), text: String::new(), picture: picture.into(), genres: vec![genre.into()], from, to: from + chrono::Duration::minutes(50) }
    }

    #[test]
    fn a_programme_is_known_by_its_name() {
        let answer = serde_json::json!({"metas": [{"id": "tt1", "name": "Badehotellet: The Movie"}, {"id": "tt2", "name": "Badehotellet"}]});
        assert_eq!(called(&answer, &plain("Badehotellet (3:6)")).as_deref(), Some("tt2"));
        assert_eq!(called(&answer, &plain("Badehotel")), None);
        assert_eq!(searchable(&show("Hammerslag (R)", "Bolig", "")).as_deref(), Some("hammerslag"));
        // Nothing to look for: it has a picture, is a match or the news, or could be anything.
        for (title, genre, picture) in [("Hammerslag", "", "http://a"), ("Danmark – Norge", "Fodbold", ""), ("TV Avisen", "Nyheder", ""), ("24", "Drama", "")] {
            assert_eq!(searchable(&show(title, genre, picture)), None, "{title}");
        }
    }

    #[test]
    fn covers_are_no_backdrops() {
        assert!(squarish("https://images.example/tile.jpg?fill=blur&fit=fill&fm=jpg&h=900&q=75&w=900"));
        assert!(!squarish("https://images.example/wide.jpg?w=1600&h=900") && !squarish("https://images.example/900x900.jpg"));
        assert!(searchable(&show("Hell's Kitchen", "Series", "http://a/t.jpg?h=900&w=900")).is_some());
    }

    #[test]
    fn a_signs_colour() {
        // Red with a white figure on it: a dark red. White on nothing: none.
        let red: Vec<u8> = [[255, 0, 30, 255], [255, 255, 255, 255]].concat().repeat(40);
        let [r, g, b] = tint_of(&red).unwrap();
        assert!(r > 100 && g < 20 && b < 40, "{r} {g} {b}");
        assert_eq!(tint_of(&[255, 255, 255, 255, 0, 0, 0, 0].repeat(40)), None);
        assert_eq!(tint_of(&[]), None);
    }
}
