//! Live TV: what is on now, which sports come next, and the guide of a day. The channels and their programmes come from
//! add-ons, in the way Stremio describes for them (docs/epg.md of its add-on SDK): a `tv` catalogue that takes a `date`
//! gives channels with programmes, one that doesn't gives only channels.

use crate::models::details::{load_meta_details_for_video, open_details_route};
use crate::{AppModel, LiveCard, LiveChannel, LiveShow, MainWindow, NavigationController, image_cache};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use core_env::DesktopEnv;
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Instant,
};
use stremio_core::{runtime::Runtime, types::addon::Descriptor};

/// The page's number in the interface.
pub const PAGE: i32 = 12;
/// A programme's data gets old quickly.
const FRESH: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const MOST_CHANNELS: usize = 600;
const MOST_CHIPS: usize = 14;
const MOST_CARDS: usize = 24;
const HOURS: i64 = 24;
/// How far back the guide goes, for add-ons that keep what was on.
const EARLIEST: i64 = -7;
const SPORT: [&str; 27] = [
    "sport", "football", "fodbold", "soccer", "tennis", "golf", "basket", "hockey", "handball", "håndbold", "boxing", "mma", "ufc", "wrestling",
    "racing", "formula", "motogp", "cycling", "cykling", "nba", "nfl", "nhl", "mlb", "cricket", "rugby", "olympic", "badminton",
];

/// One catalogue of channels.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    name: String,
    /// The add-on's address without `manifest.json`.
    base: String,
    kind: String,
    id: String,
    guide: bool,
    pages: bool,
    genres: Vec<String>,
    /// It answers only with a genre.
    needs_genre: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Channel {
    id: String,
    kind: String,
    name: String,
    logo: String,
    genres: Vec<String>,
    shows: Vec<Show>,
}

#[derive(Clone, Debug, PartialEq)]
struct Show {
    /// Its own number, by which an add-on may have it later.
    id: String,
    title: String,
    text: String,
    picture: String,
    genres: Vec<String>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
}

#[derive(Default)]
struct State {
    sources: Vec<Source>,
    at: usize,
    genre: String,
    /// Only the favourites.
    favorites: bool,
    /// Days from today.
    day: i64,
    channels: Vec<Channel>,
    loaded: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Only the newest question's answer counts.
    asked: u64,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Mutex::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_live(kind: &str) -> bool {
    let kind = kind.to_lowercase();
    kind == "tv" || ["live", "sport", "event", "iptv"].iter().any(|word| kind.contains(word))
}

fn sources(addons: &[Descriptor]) -> Vec<Source> {
    let mut found = Vec::new();
    for addon in addons {
        let Some(base) = addon.transport_url.as_str().strip_suffix("/manifest.json") else { continue };
        for catalog in addon.manifest.catalogs.iter().filter(|catalog| is_live(&catalog.r#type)) {
            let extra = |name: &str| catalog.extra.iter().find(|extra| extra.name == name);
            // (One that must be asked for something particular, like a search, isn't a list of channels.)
            if catalog.extra.iter().any(|extra| extra.is_required && !(extra.name == "genre" && !extra.options.is_empty())) {
                continue;
            }
            let name = catalog.name.clone().filter(|name| !name.is_empty());
            found.push(Source {
                name: match name {
                    Some(name) if !name.eq_ignore_ascii_case(&addon.manifest.name) => format!("{} · {name}", addon.manifest.name),
                    _ => addon.manifest.name.clone(),
                },
                base: base.to_owned(),
                kind: catalog.r#type.clone(),
                id: catalog.id.clone(),
                guide: extra("date").is_some(),
                pages: extra("skip").is_some(),
                genres: extra("genre").map(|genre| genre.options.clone()).unwrap_or_default(),
                needs_genre: extra("genre").is_some_and(|genre| genre.is_required),
            });
        }
    }
    // Those with programmes first.
    found.sort_by_key(|source| !source.guide);
    found
}

fn is_sport<'a>(words: impl IntoIterator<Item = &'a String>) -> bool {
    words.into_iter().any(|word| {
        let word = word.to_lowercase();
        SPORT.iter().any(|sport| word.contains(sport))
    })
}

/// Safe as a part of an address.
pub fn part(text: &str) -> String {
    text.bytes().fold(String::new(), |mut all, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { all.push(byte.into()) } else { all.push_str(&format!("%{byte:02X}")) }
        all
    })
}

fn address(source: &Source, extra: &[(&str, String)]) -> String {
    let extra = extra.iter().map(|(name, value)| format!("{name}={}", part(value))).collect::<Vec<_>>().join("&");
    let extra = if extra.is_empty() { extra } else { format!("/{extra}") };
    format!("{}/catalog/{}/{}{extra}.json", source.base, part(&source.kind), part(&source.id))
}

fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(all) => all.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Value::String(one) => one.split(',').map(|one| one.trim().to_owned()).filter(|one| !one.is_empty()).collect(),
        _ => Vec::new(),
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

/// A picture's address, if it is one.
fn picture(value: &Value) -> String {
    value.as_str().filter(|link| link.starts_with("http://") || link.starts_with("https://")).unwrap_or_default().to_owned()
}

fn channels(answer: &Value, kind: &str) -> Vec<Channel> {
    let list = answer["metasDetailed"].as_array().or_else(|| answer["metas"].as_array());
    let time = |value: &Value| value.as_str().and_then(|text| DateTime::parse_from_rfc3339(text).ok()).map(|time| time.with_timezone(&Utc));
    list.into_iter()
        .flatten()
        .filter_map(|meta| {
            let id = text(&meta["id"]);
            let mut shows: Vec<Show> = meta["videos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|video| {
                    let (from, to) = (time(&video["startTime"])?, time(&video["endTime"])?);
                    let title = Some(text(&video["title"])).filter(|title| !title.is_empty()).unwrap_or_else(|| text(&video["name"]));
                    (from < to).then(|| Show {
                        id: text(&video["id"]),
                        title,
                        text: text(&video["overview"]),
                        picture: Some(picture(&video["background"])).filter(|link| !link.is_empty()).unwrap_or_else(|| picture(&video["thumbnail"])),
                        genres: texts(&video["genres"]),
                        from,
                        to,
                    })
                })
                .collect();
            shows.sort_by_key(|show| show.from);
            (!id.is_empty()).then(|| Channel {
                id,
                kind: Some(text(&meta["type"])).filter(|kind| !kind.is_empty()).unwrap_or_else(|| kind.to_owned()),
                name: text(&meta["name"]),
                logo: Some(picture(&meta["logo"])).filter(|link| !link.is_empty()).unwrap_or_else(|| picture(&meta["poster"])),
                genres: [texts(&meta["genres"]), texts(&meta["genre"])].concat(),
                shows,
            })
        })
        .collect()
}

/// The time the guide shows of a day: today it begins just before now.
fn window(day: i64, now: DateTime<Local>) -> (DateTime<Utc>, DateTime<Utc>) {
    let from = if day == 0 {
        now - Duration::minutes(i64::from(now.minute() % 30) + 30) - Duration::seconds(i64::from(now.second()))
    } else {
        let date: NaiveDate = now.date_naive() + Duration::days(day);
        Local.from_local_datetime(&date.and_time(NaiveTime::MIN)).earliest().unwrap_or(now)
    };
    let from = from.with_timezone(&Utc);
    (from, from + Duration::hours(HOURS))
}

/// What came for one day after another is one channel's programme.
fn together(all: Vec<Channel>, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Channel> {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Channel> = Vec::new();
    for channel in all {
        match places.get(&channel.id) {
            Some(&at) => out[at].shows.extend(channel.shows),
            None => {
                places.insert(channel.id.clone(), out.len());
                out.push(channel);
            }
        }
    }
    for channel in &mut out {
        channel.shows.retain(|show| show.from < to && show.to > from);
        channel.shows.sort_by_key(|show| (show.from, show.to));
        // (Two at the same time would lie on each other.)
        let mut until = DateTime::<Utc>::MIN_UTC;
        channel.shows.retain(|show| {
            let fits = show.from >= until;
            if fits {
                until = show.to;
            }
            fits
        });
    }
    out
}

async fn ask(source: &Source, genre: &str, day: i64) -> anyhow::Result<Vec<Channel>> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(10)).timeout(std::time::Duration::from_secs(30)).build().unwrap_or_default()
    });
    let (from, to) = window(day, Local::now());
    let days: Vec<Option<NaiveDate>> = if source.guide { from.date_naive().iter_days().take_while(|date| *date <= to.date_naive()).map(Some).collect() } else { vec![None] };
    let one = |date: Option<NaiveDate>| async move {
        let mut all: Vec<Channel> = Vec::new();
        let mut known = HashSet::new();
        loop {
            let mut extra = Vec::new();
            if !genre.is_empty() {
                extra.push(("genre", genre.to_owned()));
            }
            if let Some(date) = date {
                extra.push(("date", date.format("%Y-%m-%d").to_string()));
            }
            if !all.is_empty() {
                extra.push(("skip", all.len().to_string()));
            }
            let answer = client.get(address(source, &extra)).send().await.and_then(reqwest::Response::error_for_status).map_err(reqwest::Error::without_url)?;
            let page = channels(&answer.json::<Value>().await.map_err(reqwest::Error::without_url)?, &source.kind);
            // (One that gives the same page again and again has no more.)
            let before = all.len();
            all.extend(page.into_iter().filter(|channel| known.insert(channel.id.clone())));
            if !source.pages || all.len() == before || all.len() >= MOST_CHANNELS {
                return anyhow::Ok(all);
            }
        }
    };
    let answers = futures::future::join_all(days.into_iter().map(one)).await;
    // A day that is missing is only a day.
    let (mut all, mut wrong) = (Vec::new(), None);
    let mut some = false;
    for answer in answers {
        match answer {
            Ok(channels) => {
                some = true;
                all.extend(channels);
            }
            Err(error) => wrong = Some(error),
        }
    }
    match wrong {
        Some(error) if !some => Err(error),
        _ => Ok(together(all, from, to)),
    }
}

fn wanted_genre(state: &State) -> String {
    let Some(source) = state.sources.get(state.at) else { return String::new() };
    if source.genres.contains(&state.genre) {
        state.genre.clone()
    } else if source.needs_genre {
        source.genres.first().cloned().unwrap_or_default()
    } else {
        String::new()
    }
}

fn load(weak: &slint::Weak<MainWindow>, quietly: bool) {
    let (source, genre, day, asked) = {
        let mut state = state();
        let Some(source) = state.sources.get(state.at).cloned() else { return };
        state.asked += 1;
        state.loading = true;
        state.failed = false;
        if !quietly {
            state.channels.clear();
        }
        (source, wanted_genre(&state), state.day, state.asked)
    };
    let weak = weak.clone();
    tokio::spawn(async move {
        let answer = ask(&source, &genre, day).await;
        {
            let mut state = state();
            if state.asked != asked {
                return;
            }
            state.loading = false;
            state.loaded = Some(Instant::now());
            match answer {
                Ok(channels) => {
                    tracing::info!(channels = channels.len(), guide = source.guide, "live channels");
                    state.channels = channels;
                }
                Err(error) => {
                    tracing::warn!(%error, "the channels didn't come");
                    state.failed = state.channels.is_empty();
                }
            }
        }
        let _ = weak.upgrade_in_event_loop(|ui| show(&ui));
    });
}

/// The page is opened, or the add-ons are others now.
pub fn opened(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>) {
    let Some(found) = runtime.model().ok().map(|model| sources(&model.ctx.profile.addons)) else { return };
    let (new, old) = {
        let mut state = state();
        let new = state.sources != found;
        if new {
            let before = state.sources.get(state.at).cloned();
            state.at = before.and_then(|before| found.iter().position(|source| *source == before)).unwrap_or(0);
            state.sources = found;
            state.genre.clear();
            state.channels.clear();
        }
        (new, state.loaded.is_none_or(|loaded| loaded.elapsed() > FRESH) && !state.loading)
    };
    if new || old {
        load(&ui.as_weak(), !new);
    }
    show(ui);
}

fn clock(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%H:%M").to_string()
}

fn day_name(day: i64) -> String {
    match day {
        0 => "Today".to_owned(),
        -1 => "Yesterday".to_owned(),
        1 => "Tomorrow".to_owned(),
        day => (Local::now().date_naive() + Duration::days(day)).format("%A %-d").to_string(),
    }
}

fn remaining(minutes: i64) -> String {
    match minutes {
        ..=0 => "Ending now".to_owned(),
        1..=89 => format!("{minutes} min left"),
        _ => format!("{} h {} min left", minutes / 60, minutes % 60),
    }
}

/// A colour of its own for a channel without pictures.
fn tone(id: &str) -> slint::Color {
    let hue = id.bytes().fold(7u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into())).wrapping_mul(137) % 360;
    slint::Color::from_hsva(hue as f32, 0.52, 0.42, 1.)
}

/// All sports together. (Add-ons name each kind by itself.)
const SPORTS: &str = "Sports";
const FAVORITES: &str = "Favorites";

fn of_genre(channel: &Channel, genre: &str) -> bool {
    if genre == SPORTS {
        return is_sport(&channel.genres) || is_sport([&channel.name]) || channel.shows.iter().any(|show| is_sport(&show.genres));
    }
    channel.genres.iter().any(|one| one == genre) || channel.shows.iter().any(|show| show.genres.iter().any(|one| one == genre))
}

/// The genres that are in it, the most frequent first.
fn genres_of(channels: &[Channel]) -> Vec<String> {
    let mut many: HashMap<&String, usize> = HashMap::new();
    for channel in channels {
        let own: HashSet<&String> = channel.genres.iter().chain(channel.shows.iter().flat_map(|show| &show.genres)).collect();
        for genre in own {
            *many.entry(genre).or_default() += 1;
        }
    }
    let mut all: Vec<_> = many.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    all.into_iter().map(|(genre, _)| genre.clone()).collect()
}

fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// The new ones into the list that is there: what stays the same stays as it is on screen.
fn keep<T: Clone + PartialEq + 'static>(old: &ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    if old.row_count() != new.len() || new.is_empty() {
        return Some(list(new));
    }
    for (i, item) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&item) {
            old.set_row_data(i, item);
        }
    }
    None
}

/// Everything the page shows, from what is known now.
fn show(ui: &MainWindow) {
    let state = state();
    let now = Utc::now();
    let (from, to) = window(state.day, Local::now());
    let minutes = |time: DateTime<Utc>| (time - from).num_seconds() as f32 / 60.;
    let source = state.sources.get(state.at);
    let guide = source.is_some_and(|source| source.guide);

    let mut chips = source.map(|source| source.genres.clone()).unwrap_or_default();
    let here = chips.is_empty();
    if here {
        chips = genres_of(&state.channels);
    }
    // Sports first: that's what live television is for.
    if here && is_sport(&chips) {
        chips.retain(|chip| !["sport", "sports"].contains(&chip.to_lowercase().as_str()));
        chips.insert(0, SPORTS.to_owned());
    }
    chips.sort_by_key(|chip| !is_sport([chip]));
    chips.truncate(MOST_CHIPS);
    if here {
        // (In the same order every day.)
        chips.sort_by_key(|chip| (chip != SPORTS, !is_sport([chip]), chip.clone()));
    }
    if chips.len() < 2 && here {
        chips.clear();
    }
    let loved = state.channels.iter().filter(|channel| crate::live_kept::is_favorite(&channel.id)).count();
    if loved > 0 {
        chips.insert(0, FAVORITES.to_owned());
    }
    let genre = if here { state.genre.clone() } else { wanted_genre(&state) };
    if !chips.is_empty() && !source.is_some_and(|source| source.needs_genre) {
        chips.insert(0, String::new());
    }

    let favorites = state.favorites && loved > 0;
    let genre = if favorites { String::new() } else { genre };
    let mut seen: Vec<&Channel> = state
        .channels
        .iter()
        .filter(|channel| if favorites { crate::live_kept::is_favorite(&channel.id) } else { !here || genre.is_empty() || of_genre(channel, &genre) })
        .collect();
    seen.sort_by_key(|channel| !crate::live_kept::is_favorite(&channel.id));
    let sporty = is_sport([&genre]);
    let card = |channel: &Channel, show: &Show| {
        let live = show.from <= now && show.to > now;
        LiveCard {
            channel_id: channel.id.as_str().into(),
            media_type: channel.kind.as_str().into(),
            channel: channel.name.as_str().into(),
            title: show.title.as_str().into(),
            note: if live { remaining((show.to - now).num_minutes()) } else { format!("{} – {}", clock(show.from), clock(show.to)) }.into(),
            badge: if live {
                "LIVE".to_owned()
            } else if show.from.with_timezone(&Local).date_naive() == Local::now().date_naive() {
                clock(show.from)
            } else {
                show.from.with_timezone(&Local).format("%a %H:%M").to_string()
            }
            .into(),
            live,
            part: if live { (now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32 } else { 0. },
            picture: image_cache::wanted(image_cache::Size::Wide, &show.picture),
            picture_url: show.picture.as_str().into(),
            logo: image_cache::wanted(image_cache::Size::Icon, &channel.logo),
            logo_url: channel.logo.as_str().into(),
            tone: tone(&channel.id),
        }
    };
    let sport = |channel: &Channel, show: &Show| is_sport(&show.genres) || is_sport(&channel.genres) || is_sport([&channel.name]) || sporty;
    let fits = |show: &Show| !here || genre.is_empty() || show.genres.is_empty() || show.genres.contains(&genre) || (genre == SPORTS && is_sport(&show.genres));

    let mut on: Vec<(&Channel, &Show)> = seen.iter().filter_map(|channel| channel.shows.iter().find(|show| show.from <= now && show.to > now).map(|show| (*channel, show))).filter(|(_, show)| fits(show)).collect();
    on.sort_by_key(|(channel, show)| !sport(channel, show));
    let mut next: Vec<(&Channel, &Show)> = seen.iter().flat_map(|channel| channel.shows.iter().filter(|show| show.from > now && show.from >= from).map(move |show| (*channel, show))).filter(|(channel, show)| sport(channel, show) && fits(show)).collect();
    next.sort_by_key(|(_, show)| show.from);
    let cards = |all: Vec<(&Channel, &Show)>| -> Vec<LiveCard> { all.into_iter().take(MOST_CARDS).map(|(channel, show)| card(channel, show)).collect() };

    let before = ui.get_live_channels();
    let rows: Vec<LiveChannel> = seen
        .iter()
        .enumerate()
        .map(|(i, channel)| {
            let mut shows: Vec<LiveShow> = channel
                .shows
                .iter()
                .map(|show| LiveShow {
                    id: show.id.as_str().into(),
                    begins: show.from.to_rfc3339().into(),
                    reminded: show.from > now && crate::live_kept::is_reminded(&channel.id, show.from),
                    kept: show.to <= now && !show.id.is_empty() && show.id != channel.id,
                    title: show.title.as_str().into(),
                    text: show.text.as_str().into(),
                    time: format!("{} – {}", clock(show.from), clock(show.to)).into(),
                    start: minutes(show.from.max(from)),
                    length: minutes(show.to.min(to)) - minutes(show.from.max(from)),
                    live: show.from <= now && show.to > now,
                    past: show.to <= now,
                    sport: is_sport(&show.genres),
                })
                .collect();
            if shows.is_empty() && guide {
                shows.push(LiveShow { title: channel.name.as_str().into(), time: "No programme".into(), start: 0., length: HOURS as f32 * 60., live: state.day == 0, ..Default::default() });
            }
            LiveChannel {
                favorite: crate::live_kept::is_favorite(&channel.id),
                id: channel.id.as_str().into(),
                media_type: channel.kind.as_str().into(),
                name: channel.name.as_str().into(),
                logo: image_cache::wanted(image_cache::Size::Icon, &channel.logo),
                logo_url: channel.logo.as_str().into(),
                tone: tone(&channel.id),
                shows: match before.row_data(i).filter(|old| old.id == channel.id.as_str()) {
                    Some(old) => keep(&old.shows, shows).unwrap_or(old.shows),
                    None => list(shows),
                },
            }
        })
        .collect();
    let first = from.with_timezone(&Local);
    // (The first half hour that is a whole one: a day begins at one, and today's window too.)
    let hours: Vec<slint::SharedString> = (0..HOURS * 2).map(|i| (first + Duration::minutes(30 * i)).format("%H:%M").to_string().into()).collect();

    ui.set_live_sources(list(state.sources.iter().map(|source| source.name.as_str().into()).collect()));
    ui.set_live_source(source.map(|source| source.name.as_str().into()).unwrap_or_default());
    ui.set_live_chips(list(chips.iter().map(|chip| chip.as_str().into()).collect()));
    ui.set_live_chip(if favorites { FAVORITES } else { genre.as_str() }.into());
    ui.set_live_opens((first.hour() * 60 + first.minute()) as f32);
    ui.set_live_day(day_name(state.day).into());
    ui.set_live_today(state.day == 0);
    ui.set_live_guide(guide);
    if let Some(new) = keep(&ui.get_live_on(), if state.day == 0 { cards(on) } else { Vec::new() }) {
        ui.set_live_on(new);
    }
    if let Some(new) = keep(&ui.get_live_next(), cards(next)) {
        ui.set_live_next(new);
    }
    if let Some(new) = keep(&before, rows) {
        ui.set_live_channels(new);
    }
    ui.set_live_hours(list(hours));
    ui.set_live_now(minutes(now));
    ui.set_live_loading(state.loading && state.channels.is_empty());
    ui.set_live_failed(state.failed);
}

pub fn setup(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>, navigation: &NavigationController) {
    let weak = ui.as_weak();
    let change = |weak: &slint::Weak<MainWindow>, what: &dyn Fn(&mut State) -> bool| {
        let anew = what(&mut state());
        if anew {
            load(weak, false);
        }
        if let Some(ui) = weak.upgrade() {
            show(&ui);
        }
    };
    ui.on_live_source_chosen({
        let weak = weak.clone();
        move |name| {
            change(&weak, &|state| {
                let Some(at) = state.sources.iter().position(|source| source.name == name.as_str()) else { return false };
                let other = at != state.at;
                state.at = at;
                if other {
                    state.genre.clear();
                }
                other
            });
        }
    });
    ui.on_live_chip_chosen({
        let weak = weak.clone();
        move |genre| {
            change(&weak, &|state| {
                state.favorites = genre == FAVORITES;
                if state.favorites {
                    return false;
                }
                let other = state.genre != genre.as_str();
                state.genre = genre.to_string();
                // (Those we found ourselves are only a view of what is here.)
                other && state.sources.get(state.at).is_some_and(|source| !source.genres.is_empty())
            });
        }
    });
    ui.on_live_day_moved({
        let weak = weak.clone();
        move |by| {
            change(&weak, &|state| {
                let day = (state.day + i64::from(by)).clamp(EARLIEST, 6);
                let other = day != state.day;
                state.day = day;
                other
            });
        }
    });
    ui.on_live_again({
        let weak = weak.clone();
        move || change(&weak, &|_| true)
    });
    ui.on_live_watch({
        let (runtime, navigation) = (runtime.clone(), navigation.clone());
        let weak = weak.clone();
        move |id, kind| {
            let id = id.to_string();
            if let Some(ui) = weak.upgrade() {
                open_details_route(&ui, &runtime, &navigation, &id);
                // One click is enough: the best source starts as soon as there is one.
                ui.set_detail_asked(true);
            }
            // (The channel itself is what plays, not the programme that happens to be on.)
            load_meta_details_for_video(&runtime, id.clone(), Some(kind.to_string()), Some(id));
        }
    });
    let live = ui.global::<crate::Live>();
    live.on_love({
        let weak = weak.clone();
        move |channel| {
            crate::live_kept::toggle_favorite(&channel);
            if let Some(ui) = weak.upgrade() {
                show(&ui);
            }
        }
    });
    live.on_remind({
        let weak = weak.clone();
        move |channel, kind, name, title, begins| {
            let Ok(from) = DateTime::parse_from_rfc3339(&begins) else { return };
            crate::live_kept::toggle_reminder(crate::live_kept::Reminder {
                channel: channel.into(),
                kind: kind.into(),
                name: name.into(),
                title: title.into(),
                from: from.with_timezone(&Utc),
            });
            if let Some(ui) = weak.upgrade() {
                show(&ui);
            }
        }
    });
    live.on_replay({
        let (runtime, navigation) = (runtime.clone(), navigation.clone());
        let weak = weak.clone();
        move |channel, kind, programme| {
            let id = channel.to_string();
            if let Some(ui) = weak.upgrade() {
                open_details_route(&ui, &runtime, &navigation, &id);
                ui.set_detail_asked(true);
            }
            load_meta_details_for_video(&runtime, id, Some(kind.to_string()), Some(programme.to_string()));
        }
    });
    live.on_watch_due({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let live = ui.global::<crate::Live>();
                live.set_due(false);
                if ui.get_show_player() {
                    ui.invoke_player_close();
                }
                ui.invoke_live_watch(live.get_due_id(), live.get_due_kind());
            }
        }
    });
    thread_local! { static CLOCK: RefCell<slint::Timer> = RefCell::default(); }
    let runtime = runtime.clone();
    CLOCK.with_borrow(|timer| {
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(30), move || {
            if let Some(ui) = weak.upgrade() {
                crate::live_kept::look(&ui);
            }
            if let Some(ui) = weak.upgrade()
                && ui.get_show_player()
            {
                programme(&ui);
            }
            if let Some(ui) = weak.upgrade()
                && ui.get_active_tab() == PAGE
                && !ui.global::<crate::Shown>().get_away()
            {
                opened(&ui, &runtime);
            }
        });
    });
}

/// The channel that is being watched, if it is one.
static ON: Mutex<Option<String>> = Mutex::new(None);

/// Something else plays now: a channel, or not.
pub fn playing(ui: &MainWindow, channel: Option<&str>) {
    *ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = channel.map(str::to_owned);
    ui.set_player_live(channel.is_some());
    programme(ui);
}

/// What the channel shows at this moment, where the player says what is on.
fn programme(ui: &MainWindow) {
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let Some(on) = on else { return };
    let now = Utc::now();
    let show = state().channels.iter().find(|channel| channel.id == on).and_then(|channel| channel.shows.iter().find(|show| show.from <= now && show.to > now)).cloned();
    let (title, from, to, part) = show.map_or_else(Default::default, |show| {
        let part = (now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32;
        (show.title, clock(show.from), clock(show.to), part)
    });
    ui.set_player_line(title.into());
    ui.set_player_live_from(from.into());
    ui.set_player_live_to(to.into());
    ui.set_player_live_part(part);
}

/// Pictures that have come.
pub fn patch(ui: &MainWindow, wide: &HashMap<&str, slint::Image>, icons: &HashMap<&str, slint::Image>) -> usize {
    let mut updated = 0;
    for cards in [ui.get_live_on(), ui.get_live_next()] {
        for i in 0..cards.row_count() {
            let Some(mut card) = cards.row_data(i) else { continue };
            let (picture, logo) = (wide.get(card.picture_url.as_str()), icons.get(card.logo_url.as_str()));
            if picture.is_none() && logo.is_none() {
                continue;
            }
            if let Some(picture) = picture {
                card.picture = picture.clone();
            }
            if let Some(logo) = logo {
                card.logo = logo.clone();
            }
            cards.set_row_data(i, card);
            updated += 1;
        }
    }
    let channels = ui.get_live_channels();
    for i in 0..channels.row_count() {
        let Some(mut channel) = channels.row_data(i) else { continue };
        if let Some(logo) = icons.get(channel.logo_url.as_str()) {
            channel.logo = logo.clone();
            channels.set_row_data(i, channel);
            updated += 1;
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn channels_with_and_without_programmes() {
        let answer = json!({"metasDetailed": [
            {"id": "a", "type": "tv", "name": "One", "poster": "https://x/y.png", "videos": [
                {"id": "2", "title": "Late", "startTime": "2026-12-27T20:00:00Z", "endTime": "2026-12-27T21:00:00Z", "genres": ["Football"]},
                {"id": "1", "title": "Early", "startTime": "2026-12-27T19:00:00Z", "endTime": "2026-12-27T20:00:00Z"},
                {"id": "3", "title": "Broken", "startTime": "2026-12-27T21:00:00Z", "endTime": "2026-12-27T20:00:00Z"},
                {"id": "4", "title": "Not a programme"}]},
            {"type": "tv", "name": "No number"}]});
        let found = channels(&answer, "tv");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].shows.iter().map(|show| show.title.as_str()).collect::<Vec<_>>(), ["Early", "Late"]);
        assert!(is_sport(&found[0].shows[1].genres) && !is_sport(&found[0].shows[0].genres));
        assert_eq!(channels(&json!({"metas": [{"id": "b", "name": "Two"}]}), "tv")[0].kind, "tv");
    }

    #[test]
    fn two_days_are_one_programme() {
        let at = |hour: i64| Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap() + Duration::hours(hour);
        let show = |title: &str, from, to| Show { id: String::new(), title: title.into(), text: String::new(), picture: String::new(), genres: vec![], from: at(from), to: at(to) };
        let channel = |shows| Channel { id: "a".into(), shows, ..Default::default() };
        let all = vec![channel(vec![show("a", 20, 23), show("over midnight", 23, 25)]), channel(vec![show("over midnight", 23, 25), show("b", 25, 26), show("too late", 50, 51)])];
        let whole = together(all, at(19), at(43));
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].shows.iter().map(|show| show.title.as_str()).collect::<Vec<_>>(), ["a", "over midnight", "b"]);
    }

    #[test]
    fn addresses_are_as_add_ons_know_them() {
        let source = Source { name: "x".into(), base: "https://a.example/cfg".into(), kind: "tv".into(), id: "all".into(), guide: true, pages: true, genres: vec![], needs_genre: false };
        assert_eq!(address(&source, &[]), "https://a.example/cfg/catalog/tv/all.json");
        assert_eq!(address(&source, &[("genre", "News & Sport".into()), ("skip", "100".into())]), "https://a.example/cfg/catalog/tv/all/genre=News%20%26%20Sport&skip=100.json");
    }
}
