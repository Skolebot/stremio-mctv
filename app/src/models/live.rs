//! Live TV: what is on now, which sports come next, and the guide of a day. The channels and their programmes come from
//! add-ons, in the way Stremio describes for them (docs/epg.md of its add-on SDK): a `tv` catalogue that takes a `date`
//! gives channels with programmes, one that doesn't gives only channels.

use crate::live_guide::{
    ALL_CHANNELS, Channel, FAVORITES, HOURS, MORE, SPORTS, Shelf, Show, Source, ask, chips, clock, day_name, groups_of, is_sport, of_genre, remaining, shelves,
    sources, team_colour, teams, two_colours, tidy, wanted_genre, window,
};
use crate::models::details::{load_meta_details_for_video, open_details_route};
use crate::{AppModel, LiveCard, LiveChannel, LiveMatch, LivePick, LiveShelf, LiveShow, LiveTeam, MainWindow, NavigationController, image_cache};
pub use crate::live_guide::part;
use chrono::{DateTime, Duration, Local, Timelike, Utc};
use core_env::DesktopEnv;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Instant,
};
use stremio_core::runtime::Runtime;

/// The page's number in the interface.
pub const PAGE: i32 = 12;
thread_local! {
    /// The channel that was opened from here last. Its own page is only on the way: whoever leaves it is here again.
    static OPENED: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn opened_here(title: Option<&str>) -> bool {
    title.is_some_and(|title| OPENED.with_borrow(|opened| opened == title))
}

/// A programme's data gets old quickly.
const FRESH: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const MOST_CARDS: usize = 24;
/// How far back the guide goes, for add-ons that keep what was on.
const EARLIEST: i64 = -7;
#[derive(Default)]
struct State {
    sources: Vec<Source>,
    at: usize,
    genre: String,
    /// The row that is opened by itself.
    shelf: String,
    /// Only the favourites.
    favorites: bool,
    /// Days from today.
    day: i64,
    channels: Vec<Channel>,
    /// The groups as the whole list has them. (An add-on tells them by the alphabet.)
    order: Vec<String>,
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
        // (A group that the list's own channels tell of is found here: then all of them are loaded.)
        let genre = if state.order.contains(&state.genre) { String::new() } else { wanted_genre(&source, &state.genre) };
        (source, genre, state.day, state.asked)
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
                    state.channels = tidy(channels);
                    if genre.is_empty() {
                        state.order = groups_of(&state.channels);
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the channels didn't come");
                    state.failed = state.channels.is_empty();
                }
            }
        }
        let _ = weak.upgrade_in_event_loop(|ui| {
            show(&ui);
            found(&ui);
        });
    });
}

thread_local! {
    /// What is searched for.
    static SOUGHT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Channels, and what is on them today, by their names.
pub fn look_for(ui: &MainWindow, runtime: &Arc<Runtime<DesktopEnv, AppModel>>, query: &str) {
    SOUGHT.set(super::search::plain(query));
    if !query.is_empty() {
        opened(ui, runtime);
    }
    found(ui);
}

fn found(ui: &MainWindow) {
    let query = SOUGHT.with_borrow(Clone::clone);
    let live = ui.global::<crate::Live>();
    let now = Utc::now();
    let mut all: Vec<((bool, u8, DateTime<Utc>), LiveCard)> = Vec::new();
    if query.chars().count() > 1 {
        let state = state();
        for channel in &state.channels {
            let named = super::search::answers(&channel.name, &query);
            let on = channel.shows.iter().find(|show| show.from <= now && show.to > now);
            let mut seen = HashSet::new();
            let hits = channel
                .shows
                .iter()
                .filter(|show| show.to > now && show.from < now + Duration::hours(30))
                .filter_map(|show| super::search::answers(&show.title, &query).map(|rank| (rank, Some(show))))
                // (A programme that comes again and again is told of once.)
                .filter(|(_, show)| show.is_some_and(|show| seen.insert(show.title.clone())))
                .take(3);
            let hits: Vec<_> = named.map(|rank| (rank, on)).into_iter().chain(hits.filter(|(_, show)| named.is_none() || show.is_some_and(|show| show.from > now))).collect();
            for (rank, show) in hits {
                all.push(((show.is_some_and(|show| show.from > now), rank, show.map_or(now, |show| show.from.max(now))), found_card(channel, show, now)));
            }
        }
    }
    all.sort_by_key(|(order, _)| *order);
    let cards = all.into_iter().take(MOST_CARDS).map(|(_, card)| card).collect();
    if let Some(new) = keep(&live.get_found(), cards) {
        live.set_found(new);
    }
}

fn found_card(channel: &Channel, show: Option<&Show>, now: DateTime<Utc>) -> LiveCard {
    let logo = if channel.own_logo { channel.logo.as_str() } else { "" };
    let mut card = LiveCard {
        channel_id: channel.id.as_str().into(),
        media_type: channel.kind.as_str().into(),
        channel: channel.name.as_str().into(),
        title: channel.name.as_str().into(),
        note: "Live".into(),
        live: true,
        logo: image_cache::wanted(image_cache::Size::Icon, logo),
        logo_url: logo.into(),
        ..Default::default()
    };
    if let Some(show) = show {
        let picture = super::channel::picture_of(show);
        card.live = show.from <= now;
        card.title = show.title.as_str().into();
        card.begins = show.from.to_rfc3339().into();
        card.note = if card.live { remaining((show.to - now).num_minutes()) } else { when(show.from, now) }.into();
        card.part = if card.live { (now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32 } else { 0. };
        card.reminded = !card.live && crate::live_kept::is_reminded(&channel.id, show.from);
        card.picture = image_cache::wanted(image_cache::Size::Wide, &picture);
        card.picture_url = picture.into();
        (card.a, card.b) = sides(show);
        if !card.a.name.is_empty() {
            card.title = format!("{} – {}", card.a.name, card.b.name).into();
        }
    }
    card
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
            state.shelf.clear();
            state.channels.clear();
        }
        (new, state.loaded.is_none_or(|loaded| loaded.elapsed() > FRESH) && !state.loading)
    };
    if new || old {
        load(&ui.as_weak(), !new);
    }
    show(ui);
}

fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// The new ones into the list that is there: what stays the same stays as it is on screen.
fn keep<T: Clone + PartialEq + 'static>(old: &ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    if old.row_count() != new.len() {
        return Some(list(new));
    }
    for (i, item) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&item) {
            old.set_row_data(i, item);
        }
    }
    None
}

/// The two teams, if it's a match.
fn sides(show: &Show) -> (LiveTeam, LiveTeam) {
    if is_sport(&show.genres) && let Some((a, b)) = teams(&show.title) { against(&a, &b) } else { Default::default() }
}

/// What only the programme that is on shows of itself.
fn pictured(show: &Show, now: DateTime<Utc>) -> LiveShow {
    if show.from > now || show.to <= now {
        return LiveShow::default();
    }
    let picture = super::channel::picture_of(show);
    let (a, b) = sides(show);
    LiveShow {
        a,
        b,
        left: remaining((show.to - now).num_minutes()).into(),
        picture: image_cache::kept(image_cache::Size::Broad, &picture),
        picture_url: picture.into(),
        ..Default::default()
    }
}

thread_local! {
    /// The programme that is chosen in the guide: its channel, and when it begins.
    static CHOSEN: RefCell<(String, String)> = RefCell::default();
}

/// Tells about the chosen programme, or else about the first that is on.
fn pick(ui: &MainWindow, seen: &[&Channel], now: DateTime<Utc>) {
    let (id, begins) = CHOSEN.with_borrow(Clone::clone);
    let on = |show: &&Show| show.from <= now && show.to > now;
    let found = seen
        .iter()
        .find(|channel| channel.id == id)
        .and_then(|channel| channel.shows.iter().find(|show| show.from.to_rfc3339() == begins).map(|show| (*channel, show)))
        .or_else(|| seen.iter().find_map(|channel| channel.shows.iter().find(on).or(channel.shows.first()).map(|show| (*channel, show))));
    let Some((channel, show)) = found else { return ui.global::<crate::Live>().set_pick(LivePick::default()) };
    let live = on(&show);
    let picture = super::channel::picture_of(show);
    let logo = if channel.own_logo { channel.logo.as_str() } else { "" };
    let times = format!("{} – {}", clock(show.from), clock(show.to));
    let day = show.from.with_timezone(&Local);
    ui.global::<crate::Live>().set_pick(LivePick {
        channel_id: channel.id.as_str().into(),
        media_type: channel.kind.as_str().into(),
        channel: channel.name.as_str().into(),
        logo: image_cache::wanted(image_cache::Size::Icon, logo),
        logo_url: logo.into(),
        favorite: crate::live_kept::is_favorite(&channel.id),
        note: if live {
            format!("{times}, {}", remaining((show.to - now).num_minutes()))
        } else if day.date_naive() == Local::now().date_naive() {
            times
        } else {
            format!("{} {times}", day.format("%A"))
        }
        .into(),
        show: LiveShow {
            id: show.id.as_str().into(),
            begins: show.from.to_rfc3339().into(),
            reminded: show.from > now && crate::live_kept::is_reminded(&channel.id, show.from),
            kept: show.to <= now && !show.id.is_empty() && show.id != channel.id,
            title: show.title.as_str().into(),
            text: show.text.as_str().into(),
            live,
            past: show.to <= now,
            a: sides(show).0,
            b: sides(show).1,
            picture: image_cache::kept(image_cache::Size::Broad, &picture),
            picture_url: picture.into(),
            ..Default::default()
        },
    });
}

/// When it comes, in a few words.
fn when(from: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (minutes, day) = ((from - now).num_minutes(), from.with_timezone(&Local));
    if minutes < 60 {
        format!("In {} min", minutes.max(1))
    } else if day.date_naive() == Local::now().date_naive() {
        clock(from)
    } else {
        day.format("%a %H:%M").to_string()
    }
}

/// Two teams that play each other.
fn against(a: &str, b: &str) -> (LiveTeam, LiveTeam) {
    let (home, guest) = two_colours(a, b);
    let in_colour = |name: &str, [r, g, b]: [u8; 3]| LiveTeam { colour: slint::Color::from_rgb_u8(r, g, b), ..team(name) };
    (in_colour(a, home), in_colour(b, guest))
}

fn team(name: &str) -> LiveTeam {
    let [r, g, b] = team_colour(name);
    // (`FC København` is a K.)
    let word = name.split_whitespace().find(|word| !["fc", "if", "bk", "ac", "as", "cf", "sc", "sv", "fk", "ik"].contains(&word.to_lowercase().as_str())).unwrap_or(name);
    LiveTeam {
        name: name.into(),
        letter: word.chars().next().unwrap_or('?').to_uppercase().to_string().into(),
        colour: slint::Color::from_rgb_u8(r, g, b),
        followed: crate::live_kept::follows(name),
    }
}

/// What is on, what comes, and a banner of the best of it.
fn watch_page(ui: &MainWindow, seen: &[&Channel], now: DateTime<Utc>, card: &dyn Fn(&Channel, &Show) -> LiveCard, sport: &dyn Fn(&Channel, &Show) -> bool) {
    let live = ui.global::<crate::Live>();
    let on: Vec<(&Channel, &Show)> = seen.iter().filter_map(|channel| channel.shows.iter().find(|show| show.from <= now && show.to > now).map(|show| (*channel, show))).collect();
    let paired = |channel: &Channel, show: &Show| {
        let mut card = card(channel, show);
        let picture = super::channel::picture_of(show);
        card.picture = image_cache::wanted(image_cache::Size::Wide, &picture);
        card.picture_url = picture.into();
        if !card.live {
            card.note = when(show.from, now).into();
        }
        if sport(channel, show)
            && let Some((a, b)) = teams(&show.title)
        {
            (card.a, card.b) = against(&a, &b);
            card.title = format!("{a} – {b}").into();
        }
        card
    };
    let put = |old: ModelRc<LiveCard>, new: Vec<LiveCard>, set: &dyn Fn(ModelRc<LiveCard>)| {
        if let Some(new) = keep(&old, new) {
            set(new);
        }
    };
    put(live.get_on(), on.iter().take(MOST_CARDS).map(|(channel, show)| paired(channel, show)).collect(), &|new| live.set_on(new));

    let mut coming: Vec<(&Channel, &Show)> = seen.iter().flat_map(|channel| channel.shows.iter().filter(|show| show.from > now).map(move |show| (*channel, show))).collect();
    coming.sort_by_key(|(_, show)| show.from);
    let mut sports: Vec<_> = on.iter().chain(&coming).filter(|(channel, show)| sport(channel, show)).take(MOST_CARDS).collect();
    sports.sort_by_key(|(_, show)| teams(&show.title).is_none());
    put(live.get_sports(), sports.into_iter().map(|(channel, show)| paired(channel, show)).collect(), &|new| live.set_sports(new));

    put(live.get_more(), on.iter().chain(&coming).filter(|(channel, show)| sport(channel, show) && teams(&show.title).is_none()).take(MOST_CARDS).map(|(channel, show)| paired(channel, show)).collect(), &|new| live.set_more(new));

    let said = |show: &Show, words: &[&str]| show.genres.iter().any(|genre| words.iter().any(|word| genre.to_lowercase().contains(word)));
    let mut told = std::collections::HashSet::new();
    let films = coming.iter().filter(|(channel, show)| {
        let long = (show.to - show.from).num_minutes();
        show.from < now + Duration::hours(14) && long >= 70 && (said(show, &["movie", "film"]) || (long >= 85 && !said(show, &["series", "news", "nyheder", "reality", "talk"]))) && !sport(channel, show) && told.insert(show.title.to_lowercase())
    });
    put(live.get_films(), films.take(MOST_CARDS).map(|(channel, show)| paired(channel, show)).collect(), &|new| live.set_films(new));
    let soon = coming.iter().filter(|(_, show)| show.from < now + Duration::minutes(60) && (show.to - show.from).num_minutes() >= 15);
    put(live.get_soon(), soon.take(MOST_CARDS).map(|(channel, show)| paired(channel, show)).collect(), &|new| live.set_soon(new));

    // The banner: a picture it needs, and best something of one's own channels.
    let first: Vec<Show> = on.iter().take(14).map(|(_, show)| (*show).clone()).collect();
    super::channel::find(ui, &first);
    let mut best: Vec<_> = on.iter().take(14).filter(|(_, show)| !super::channel::picture_of(show).is_empty()).collect();
    best.sort_by_key(|(channel, show)| (super::channel::squarish(&super::channel::picture_of(show)), !crate::live_kept::is_favorite(&channel.id), show.text.is_empty()));
    let banner = best.into_iter().take(5).map(|(channel, show)| {
        let mut card = paired(channel, show);
        let picture = super::channel::picture_of(show);
        let sharp = super::board::sharper(&picture).unwrap_or_default();
        let large = image_cache::wanted(image_cache::Size::Full, &sharp);
        card.picture = if large.size().width > 0 { large } else { image_cache::wanted(image_cache::Size::Full, &picture) };
        card.picture_url = picture.into();
        card.sharp_url = sharp.into();
        card
    });
    put(live.get_banner(), banner.collect(), &|new| live.set_banner(new));
}

/// Who plays against whom, and whom somebody follows.
fn sport_page(ui: &MainWindow, channels: &[Channel], now: DateTime<Utc>, sport: &dyn Fn(&Channel, &Show) -> bool) {
    let live = ui.global::<crate::Live>();
    let config = crate::config::load_config();
    let mut told = HashSet::new();
    let mut found: Vec<Match> = channels
        .iter()
        .flat_map(|channel| channel.shows.iter().map(move |show| (channel, show)))
        .filter(|(channel, show)| show.to > now && sport(channel, show))
        .filter_map(|(channel, show)| {
            let pair = teams(&show.title)?;
            // (The same match on several channels is one: the first that has it.)
            told.insert((pair.clone(), show.from)).then(|| Match {
                basketball: show.genres.iter().chain(&channel.genres).chain([&show.title, &channel.name]).any(|word| ["basket", "nba"].iter().any(|sport| word.to_lowercase().contains(sport))),
                score: (config.live_scores && show.from <= now).then(|| crate::scores::of(&pair.0, &pair.1, show.from)).flatten(),
                pair,
                from: show.from,
                to: Some(show.to),
                title: show.title.clone(),
                channel_id: channel.id.clone(),
                kind: channel.kind.clone(),
                channel: channel.name.clone(),
                genre: show.genres.first().cloned().unwrap_or_default(),
                league: "",
                on: show.from <= now,
            })
        })
        .collect();
    if config.live_scores {
        ask_scores(ui, found.iter().filter(|one| one.on).map(|one| crate::scores::Wanted { a: one.pair.0.clone(), b: one.pair.1.clone(), from: one.from, to: one.to.unwrap_or(now), basketball: one.basketball }).collect());
        // The matches everybody knows, whether a channel has them or not.
        for fixture in crate::scores::fixtures() {
            let both = |a: &str, b: &str| crate::scores::same(&fixture.home, a) && crate::scores::same(&fixture.away, b);
            let near = |one: &Match| (one.from - fixture.from).num_minutes().abs() < 90 && (both(&one.pair.0, &one.pair.1) || both(&one.pair.1, &one.pair.0));
            if let Some(one) = found.iter_mut().find(|one| near(one)) {
                one.league = fixture.league;
                continue;
            }
            found.push(Match {
                channel_id: fixture.id(),
                title: format!("{} – {}", fixture.home, fixture.away),
                from: fixture.from,
                to: None,
                kind: "match".into(),
                channel: fixture.league.into(),
                // (Where it opens.)
                genre: if fixture.league != "NBA" { "" } else if config.nba_at_hbo { "HBO Max" } else { "League Pass" }.into(),
                league: fixture.league,
                on: fixture.live,
                basketball: fixture.score.as_ref().is_some_and(|score| score.basketball),
                pair: (fixture.home, fixture.away),
                score: fixture.score,
            });
        }
    }
    found.sort_by_key(|one| one.from);
    let followed = crate::live_kept::teams();
    let mine = |one: &Match| followed.iter().any(|team| crate::scores::same(team, &one.pair.0) || crate::scores::same(team, &one.pair.1));
    crate::live_kept::expect(found.iter().filter(|one| mine(one)).map(|one| crate::live_kept::Reminder { channel: one.channel_id.clone(), kind: one.kind.clone(), name: one.channel.clone(), title: one.title.clone(), from: one.from }).collect());
    // One league, if that was chosen.
    let mut leagues: Vec<&str> = found.iter().map(|one| one.league).filter(|league| !league.is_empty()).collect();
    leagues.sort_by_key(|league| crate::scores::rank(league));
    leagues.dedup();
    leagues.insert(0, "");
    let chosen = live.get_league();
    if leagues.contains(&chosen.as_str()) {
        found.retain(|one| chosen.is_empty() || one.league == chosen.as_str());
    } else {
        live.set_league("".into());
    }
    if let Some(new) = keep(&live.get_leagues(), leagues.into_iter().map(Into::into).collect()) {
        live.set_leagues(new);
    }
    let one = |one: &Match| {
        let (a, b) = against(&one.pair.0, &one.pair.1);
        LiveMatch {
            a,
            b,
            channel_id: one.channel_id.as_str().into(),
            media_type: one.kind.as_str().into(),
            channel: one.channel.as_str().into(),
            title: one.title.as_str().into(),
            begins: one.from.to_rfc3339().into(),
            score: one.score.as_ref().map(|score| format!("{} – {}", score.a, score.b)).unwrap_or_default().into(),
            time: if let Some(score) = &one.score { score.part.as_str().into() } else if one.on { "LIVE".into() } else { when(one.from, now).into() },
            note: match one.to {
                Some(to) if one.on => remaining((to - now).num_minutes()),
                _ => one.genre.clone(),
            }
            .into(),
            live: one.on,
            reminded: crate::live_kept::is_reminded(&one.channel_id, one.from),
            outside: one.to.is_none(),
        }
    };
    live.set_scored(found.iter().any(|one| one.score.is_some() || !one.league.is_empty()));
    let main = found.iter().position(|one| one.on && mine(one)).or_else(|| found.iter().position(|one| one.on)).or_else(|| found.iter().position(&mine)).or(if found.is_empty() { None } else { Some(0) });
    let first = main.map(|at| found.remove(at));
    if let Some(Match { pair, score: Some(new), .. }) = &first {
        // (Baskets are too many to celebrate.)
        let old = STOOD.replace(Some((pair.clone(), new.a, new.b)));
        if let Some((_, a, b)) = old.filter(|(old, ..)| old == pair && !new.basketball)
            && (new.a > a || new.b > b)
        {
            live.set_goal_of(i32::from(new.a <= a));
            live.set_goal(live.get_goal() + 1);
        }
    }
    live.set_main(first.as_ref().map(&one).unwrap_or_default());
    let (own, others): (Vec<_>, Vec<_>) = found.iter().partition(|one| mine(one));
    if let Some(new) = keep(&live.get_own(), own.into_iter().take(20).map(&one).collect()) {
        live.set_own(new);
    }
    if let Some(new) = keep(&live.get_others(), others.into_iter().take(40).map(&one).collect()) {
        live.set_others(new);
    }
    // Those that are followed first, then whoever plays next.
    let mut names = followed.clone();
    for one in first.iter().chain(&found) {
        for name in [&one.pair.0, &one.pair.1] {
            if names.len() < 40 && !names.iter().any(|other| crate::scores::same(other, name)) {
                names.push(name.clone());
            }
        }
    }
    // (Nobody jumps to another place while the page is open.)
    let old: Vec<String> = live.get_teams().iter().map(|team| team.name.to_string()).collect();
    if !old.is_empty() && names.iter().all(|name| old.contains(name)) && old.iter().all(|name| names.contains(name)) {
        names = old;
    }
    if let Some(new) = keep(&live.get_teams(), names.iter().map(|name| team(name)).collect()) {
        live.set_teams(new);
    }
}

/// A match, from the guide or from the leagues' own plan.
struct Match {
    pair: (String, String),
    from: DateTime<Utc>,
    /// None for one that no channel has.
    to: Option<DateTime<Utc>>,
    title: String,
    channel_id: String,
    kind: String,
    channel: String,
    genre: String,
    league: &'static str,
    on: bool,
    basketball: bool,
    score: Option<crate::scores::Score>,
}

thread_local! {
    /// How the match at the top stood last.
    static STOOD: RefCell<Option<((String, String), u16, u16)>> = const { RefCell::new(None) };
}

/// (Only for somebody who looks at the matches.)
fn ask_scores(ui: &MainWindow, wanted: Vec<crate::scores::Wanted>) {
    if ui.get_active_tab() != PAGE || ui.get_show_player() || ui.global::<crate::Live>().get_part() != 2 || ui.global::<crate::Shown>().get_away() {
        return;
    }
    let weak = ui.as_weak();
    tokio::spawn(async move {
        let (scores, plan) = futures::future::join(crate::scores::ask(wanted), crate::scores::ask_plan()).await;
        if scores || plan {
            let _ = weak.upgrade_in_event_loop(|ui| refresh(&ui));
        }
    });
}

thread_local! {
    static TICKS: slint::Timer = slint::Timer::default();
    static LOOKS: slint::Timer = slint::Timer::default();
}

/// Something more is known: the page shows it, if it's open.
pub fn refresh(ui: &MainWindow) {
    if ui.get_active_tab() == PAGE {
        show(ui);
    }
}

/// The light that a picture throws on the page below it: the picture itself, upside down and quite out of focus.
fn spill(weak: slint::Weak<MainWindow>, picture: String) {
    const WIDE: u32 = 96;
    const HIGH: u32 = 40;
    tokio::spawn(async move {
        let Some(found) = image_cache::picture(&picture).await else { return };
        let made = tokio::task::spawn_blocking(move || {
            let whole = image::RgbaImage::from_raw(found.width(), found.height(), found.as_bytes().to_vec())?;
            let small = image::imageops::flip_vertical(&image::imageops::thumbnail(&whole, WIDE, HIGH));
            Some(image::imageops::blur(&small, 5.0))
        })
        .await
        .ok()
        .flatten();
        let Some(made) = made else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let light = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(made.as_raw(), WIDE, HIGH);
            let live = ui.global::<crate::Live>();
            live.set_spill(slint::Image::from_rgba8(light));
            live.set_spill_of(picture.into());
        });
    });
}

/// The rows into those that are there. A row of favourites comes and goes without the others being made anew, so
/// they stay where they were scrolled to.
fn put_shelves(old: &ModelRc<LiveShelf>, new: Vec<LiveShelf>) -> Option<ModelRc<LiveShelf>> {
    let same = |a: &LiveShelf, b: &LiveShelf| a.title == b.title && a.mixed == b.mixed && a.whole == b.whole && a.at.iter().eq(b.at.iter());
    let titles: Vec<_> = old.iter().map(|shelf| shelf.title).collect();
    if let Some(model) = old.as_any().downcast_ref::<VecModel<LiveShelf>>() {
        let first_is = |shelf: Option<&slint::SharedString>| shelf.is_some_and(|title| title.as_str() == FAVORITES);
        if new.len() == titles.len() + 1 && first_is(new.first().map(|shelf| &shelf.title)) && new[1..].iter().map(|shelf| &shelf.title).eq(&titles) {
            model.insert(0, new[0].clone());
        } else if new.len() + 1 == titles.len() && first_is(titles.first()) && new.iter().map(|shelf| &shelf.title).eq(&titles[1..]) {
            model.remove(0);
        }
    }
    if old.row_count() != new.len() || !old.iter().zip(&new).all(|(old, new)| old.title == new.title) {
        return Some(list(new));
    }
    for (i, shelf) in new.into_iter().enumerate() {
        if old.row_data(i).is_some_and(|old| !same(&old, &shelf)) {
            old.set_row_data(i, shelf);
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

    let here = source.is_none_or(|source| source.genres.is_empty()) || state.order.contains(&state.genre);
    let mut chips = chips(source, &state.channels);
    if !state.order.is_empty() {
        chips.sort_by_key(|chip| (!is_sport([chip]), state.order.iter().position(|group| group == chip).unwrap_or(usize::MAX)));
    }
    let loved = state.channels.iter().filter(|channel| crate::live_kept::is_favorite(&channel.id)).count();
    if loved > 0 {
        chips.insert(0, FAVORITES.to_owned());
    }
    let genre = if here { state.genre.clone() } else { source.map(|source| wanted_genre(source, &state.genre)).unwrap_or_default() };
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
    if guide {
        seen.sort_by_key(|channel| !crate::live_kept::is_favorite(&channel.id));
    }
    // (A name that the guide has twice says which is which.)
    let mut names: HashMap<&str, usize> = HashMap::new();
    for channel in &seen {
        *names.entry(&channel.name).or_default() += 1;
    }
    // The picture only when it says which channel it is.
    let logo = |channel: &Channel| if channel.own_logo { channel.logo.clone() } else { String::new() };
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
            logo: image_cache::wanted(image_cache::Size::Icon, &logo(channel)),
            logo_url: logo(channel).into(),
            text: show.text.as_str().into(),
            begins: show.from.to_rfc3339().into(),
            reminded: !live && crate::live_kept::is_reminded(&channel.id, show.from),
            favorite: crate::live_kept::is_favorite(&channel.id),
            ..Default::default()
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
                    ..pictured(show, now)
                })
                .collect();
            if shows.is_empty() && guide {
                shows.push(LiveShow { title: channel.name.as_str().into(), time: "No programme".into(), start: 0., length: HOURS as f32 * 60., live: state.day == 0, ..Default::default() });
            }
            LiveChannel {
                favorite: crate::live_kept::is_favorite(&channel.id),
                id: channel.id.as_str().into(),
                media_type: channel.kind.as_str().into(),
                name: if guide && names[channel.name.as_str()] > 1 && !channel.quality.is_empty() { format!("{} · {}", channel.name, channel.quality).into() } else { channel.name.as_str().into() },
                country: channel.country.as_str().into(),
                quality: channel.quality.as_str().into(),
                logo: image_cache::wanted(image_cache::Size::Icon, &logo(channel)),
                logo_url: logo(channel).into(),
                shows: match before.row_data(i).filter(|old| old.id == channel.id.as_str()) {
                    Some(old) => keep(&old.shows, shows).unwrap_or(old.shows),
                    None => list(shows),
                },
            }
        })
        .collect();
    if guide && state.day == 0 {
        watch_page(ui, &seen, now, &card, &sport);
    }
    if !guide && ui.global::<crate::Live>().get_more().row_count() > 0 {
        ui.global::<crate::Live>().set_more(ModelRc::default());
    }
    sport_page(ui, if guide && state.day == 0 { &state.channels } else { &[] }, now, &sport);
    if guide {
        // (Those that have no picture may be known by their names. Only what is on, of the first ones.)
        let bare: Vec<Show> = seen.iter().take(60).filter_map(|channel| channel.shows.iter().find(|show| show.from <= now && show.to > now && show.picture.is_empty())).cloned().collect();
        super::channel::find(ui, &bare);
        pick(ui, &seen, now);
    }
    // Without programmes the channels stand in rows; one that is chosen, or opened, fills the page.
    let chosen = if favorites { FAVORITES } else { genre.as_str() };
    let mut opened = String::new();
    let rows_of = if seen.is_empty() {
        Vec::new()
    } else if guide {
        // (Sports have a page of their own, and what's on a row; here are the groups as the list has them.)
        let own = |channel: &Channel| Channel { shows: Vec::new(), ..channel.clone() };
        shelves(&seen.iter().map(|channel| own(channel)).collect::<Vec<_>>(), crate::live_kept::is_favorite).into_iter().filter(|shelf| shelf.title != SPORTS).collect()
    } else if favorites || (!genre.is_empty() && !source.is_some_and(|source| source.needs_genre)) {
        vec![Shelf { title: chosen.to_owned(), channels: (0..seen.len()).collect() }]
    } else {
        // (Nothing is left out here, so the places are those of the whole list.)
        let mut all = shelves(&state.channels, crate::live_kept::is_favorite);
        if let Some(at) = all.iter().position(|shelf| shelf.title == state.shelf) {
            opened.clone_from(&state.shelf);
            all = vec![all.swap_remove(at)];
        }
        all
    };
    let alone = !guide && rows_of.len() == 1;
    let rows_of: Vec<LiveShelf> = rows_of
        .into_iter()
        .map(|shelf| LiveShelf {
            mixed: favorites || !genre.is_empty() || [FAVORITES, SPORTS, MORE, ALL_CHANNELS].contains(&shelf.title.as_str()),
            whole: alone || shelf.title == ALL_CHANNELS,
            at: list(shelf.channels.iter().map(|&at| at as i32).collect()),
            title: shelf.title.into(),
        })
        .collect();

    let first = from.with_timezone(&Local);
    // (The first half hour that is a whole one: a day begins at one, and today's window too.)
    let hours: Vec<slint::SharedString> = (0..HOURS * 2).map(|i| (first + Duration::minutes(30 * i)).format("%H:%M").to_string().into()).collect();

    ui.set_live_sources(list(state.sources.iter().map(|source| source.name.as_str().into()).collect()));
    ui.set_live_source(source.map(|source| source.name.as_str().into()).unwrap_or_default());
    ui.set_live_chips(list(chips.iter().map(|chip| chip.as_str().into()).collect()));
    ui.set_live_chip(chosen.into());
    ui.set_live_opened(opened.into());
    if let Some(new) = put_shelves(&ui.get_live_shelves(), rows_of) {
        ui.set_live_shelves(new);
    }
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
                    state.shelf.clear();
                    state.order.clear();
                }
                other
            });
        }
    });
    ui.on_live_chip_chosen({
        let weak = weak.clone();
        move |genre| {
            change(&weak, &|state| {
                state.shelf.clear();
                state.favorites = genre == FAVORITES;
                if state.favorites {
                    return false;
                }
                let other = state.genre != genre.as_str();
                state.genre = genre.to_string();
                // (Those we found ourselves are only a view of what is here.)
                other && !state.order.contains(&state.genre) && !(genre.is_empty() && !state.order.is_empty()) && state.sources.get(state.at).is_some_and(|source| !source.genres.is_empty())
            });
        }
    });
    ui.on_live_shelf_chosen({
        let weak = weak.clone();
        move |title| {
            change(&weak, &|state| {
                state.shelf = title.to_string();
                false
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
            // (No channel has it: where it is shown opens in the browser.)
            if id.starts_with("match:") {
                if let Err(error) = open::that(crate::scores::place_of(&id, crate::config::load_config().nba_at_hbo)) {
                    tracing::warn!(%error, "could not open the browser");
                }
                return;
            }
            OPENED.set(id.clone());
            if let Some(ui) = weak.upgrade() {
                super::several::peek_over(&ui);
                open_details_route(&ui, &runtime, &navigation, &id);
                // One click is enough: the best source starts as soon as there is one.
                ui.set_detail_asked(true);
            }
            // (The channel itself is what plays, not the programme that happens to be on.)
            load_meta_details_for_video(&runtime, id.clone(), Some(kind.to_string()), Some(id));
        }
    });
    LOOKS.with(|looks| {
        let weak = weak.clone();
        looks.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), move || drop(weak.upgrade().map(|ui| look_at_it(&ui))));
    });
    // What is on goes on while the page is looked at.
    TICKS.with(|ticks| {
        let weak = weak.clone();
        ticks.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(20), move || {
            if let Some(ui) = weak.upgrade().filter(|ui| !ui.get_show_player() && !ui.get_show_details() && !ui.global::<crate::Shown>().get_away()) {
                refresh(&ui);
            }
        });
    });
    let live = ui.global::<crate::Live>();
    live.on_scores_site(|| drop(open::that("https://sportscore.com/")));
    live.on_peek({
        let weak = weak.clone();
        move |id, kind| {
            let base = { let state = state(); state.sources.get(state.at).map(|source| source.base.clone()) };
            if let (Some(ui), Some(base)) = (weak.upgrade(), base) {
                super::several::peek(&ui, base, &id, &kind);
            }
        }
    });
    live.on_peek_over({
        let weak = weak.clone();
        move || drop(weak.upgrade().map(|ui| super::several::peek_over(&ui)))
    });
    live.on_want(|picture| {
        image_cache::wanted(image_cache::Size::Broad, &picture);
    });
    FLIPPING.with_borrow_mut(|flipping| flipping.controls = Some((runtime.clone(), navigation.clone())));
    live.on_flip({
        let weak = weak.clone();
        move |by| drop(weak.upgrade().map(|ui| flip(&ui, by)))
    });
    live.on_last({
        let weak = weak.clone();
        move || drop(weak.upgrade().map(|ui| last(&ui)))
    });
    live.on_tune({
        let weak = weak.clone();
        move |id, kind| drop(weak.upgrade().map(|ui| tune(&ui, &id, &kind)))
    });
    live.on_add_shown({
        let weak = weak.clone();
        move || drop(weak.upgrade().map(|ui| more(&ui)))
    });
    live.on_cell_heard({
        let weak = weak.clone();
        move |which| drop(weak.upgrade().map(|ui| super::several::hear(&ui, usize::try_from(which).unwrap_or(0))))
    });
    live.on_cell_closed({
        let weak = weak.clone();
        move |at| drop(weak.upgrade().map(|ui| super::several::remove(&ui, usize::try_from(at).unwrap_or(usize::MAX))))
    });
    live.on_only({
        let weak = weak.clone();
        move |which| drop(weak.upgrade().map(|ui| only(&ui, which)))
    });
    live.on_start_over({
        let (weak, runtime, navigation) = (weak.clone(), runtime.clone(), navigation.clone());
        move || {
            let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
            let (Some(ui), Some(on)) = (weak.upgrade(), on) else { return };
            let again = ui.global::<crate::Live>().get_again();
            let kind = state().channels.iter().find(|channel| channel.id == on).map(|channel| channel.kind.clone());
            if let Some(kind) = kind.filter(|_| !again.is_empty()) {
                crate::models::details::instead(&ui, &runtime, &navigation, &on, &kind, Some(&again));
                FLIPPING.with_borrow_mut(|flipping| flipping.again = again.to_string());
                let weak = weak.clone();
                // (Many guides number their programmes, but only some add-ons keep them.)
                slint::Timer::single_shot(std::time::Duration::from_secs(9), move || {
                    let missed = FLIPPING.with_borrow_mut(|flipping| {
                        let missed = flipping.again == again.as_str();
                        if missed {
                            flipping.never.insert(std::mem::take(&mut flipping.again));
                        }
                        missed
                    });
                    if let Some(ui) = weak.upgrade().filter(|ui| missed && ui.get_show_player()) {
                        ui.set_detail_asked(false);
                        programme(&ui);
                        say(&ui, "This Programme Can’t Be Started Over".to_owned());
                    }
                });
            }
        }
    });
    live.on_mini_shown({
        let weak = weak.clone();
        move |out| drop(weak.upgrade().map(|ui| mini(&ui, out)))
    });
    live.on_mini_chosen({
        let weak = weak.clone();
        move |kind| {
            FLIPPING.with_borrow_mut(|flipping| flipping.kind = kind.to_string());
            if let Some(ui) = weak.upgrade() {
                fill(&ui, true);
            }
        }
    });
    live.on_corner_back({
        let (weak, navigation) = (weak.clone(), navigation.clone());
        move || {
            let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
            let (Some(ui), Some(on)) = (weak.upgrade(), on) else { return };
            OPENED.set(on.clone());
            ui.set_live_corner(false);
            navigation.dispatch_and_project(&ui, crate::NavigationIntent::OpenDetails { media_id: on });
            navigation.dispatch_and_project(&ui, crate::NavigationIntent::OpenPlayer);
            ui.invoke_focus_app_shortcuts();
            ui.invoke_player_activity();
        }
    });
    live.on_turned({
        let weak = weak.clone();
        // (What's on and the matches are of today, and of all channels.)
        move || {
            change(&weak, &|state| {
                state.favorites = false;
                let other = state.day != 0 || (!state.genre.is_empty() && !state.order.contains(&state.genre) && state.sources.get(state.at).is_some_and(|source| !source.genres.is_empty()));
                state.genre.clear();
                state.day = 0;
                other
            });
        }
    });
    live.on_league_chosen({
        let weak = weak.clone();
        move |league| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<crate::Live>().set_league(league);
                show(&ui);
            }
        }
    });
    live.on_follow({
        let weak = weak.clone();
        move |team| {
            crate::live_kept::toggle_team(&team);
            if let Some(ui) = weak.upgrade() {
                show(&ui);
            }
        }
    });
    live.on_light({
        let weak = weak.clone();
        move |picture| spill(weak.clone(), picture.to_string())
    });
    live.on_choose({
        let weak = weak.clone();
        move |channel, begins| {
            CHOSEN.set((channel.into(), begins.into()));
            if let Some(ui) = weak.upgrade() {
                show(&ui);
            }
        }
    });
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
                super::channel::show(&ui);
                show(&ui);
                found(&ui);
            }
        }
    });
    live.on_replay({
        let (runtime, navigation) = (runtime.clone(), navigation.clone());
        let weak = weak.clone();
        move |channel, kind, programme| {
            let id = channel.to_string();
            OPENED.set(id.clone());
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
                super::channel::tick(&ui);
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

/// What changing channels needs to know.
#[derive(Default)]
struct Flipping {
    controls: Option<(Arc<Runtime<DesktopEnv, AppModel>>, NavigationController)>,
    /// The channels that were watched, the newest first. (The second is where "last channel" goes.)
    recent: Vec<String>,
    /// The one that was turned to, until it is asked for.
    to: Option<(String, String)>,
    timer: slint::Timer,
    /// The one whose picture is there.
    played: String,
    /// The programme that is asked for from its beginning, and those that aren't to be had.
    again: String,
    never: HashSet<String>,
    /// What the guide in the player shows.
    kind: String,
    at: usize,
}

thread_local! { static FLIPPING: RefCell<Flipping> = RefCell::default(); }

const RECENT: &str = "Recents";

/// The channels in the order they are leafed through, and which of them is on.
fn row() -> (Vec<(String, String)>, Option<usize>) {
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let all: Vec<(String, String)> = state().channels.iter().map(|channel| (channel.id.clone(), channel.kind.clone())).collect();
    let at = on.and_then(|on| all.iter().position(|(id, _)| *id == on));
    (all, at)
}

pub fn flip(ui: &MainWindow, by: i32) {
    let (all, Some(at)) = row() else { return };
    let to = (at as i64 + i64::from(by)).rem_euclid(all.len() as i64) as usize;
    tune(ui, &all[to].0, &all[to].1);
}

fn last(ui: &MainWindow) {
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let before = FLIPPING.with_borrow(|flipping| flipping.recent.iter().find(|id| Some(*id) != on.as_ref()).cloned());
    let kind = before.as_ref().and_then(|before| state().channels.iter().find(|channel| channel.id == *before).map(|channel| channel.kind.clone()));
    if let (Some(before), Some(kind)) = (before, kind) {
        tune(ui, &before, &kind);
    }
}

/// Another channel in the same player. It says at once which one it is; it is asked for as soon as the keys rest.
fn tune(ui: &MainWindow, id: &str, kind: &str) {
    let live = ui.global::<crate::Live>();
    if live.get_adding() {
        mini(ui, false);
        let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let found = {
            let state = state();
            let base = state.sources.get(state.at).map(|source| source.base.clone());
            base.zip(state.channels.iter().find(|channel| channel.id == id).map(|channel| channel.name.clone()))
        };
        if let Some((base, name)) = found.filter(|_| on.as_deref() != Some(id)) {
            super::several::add(ui, base, id, kind, &name);
        }
        return;
    }
    let same = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_deref() == Some(id);
    mini(ui, false);
    if same {
        return;
    }
    let now = Utc::now();
    let found = state().channels.iter().find(|channel| channel.id == id).map(|channel| {
        let title = channel.shows.iter().find(|show| show.from <= now && show.to > now).map(|show| show.title.clone()).unwrap_or_default();
        (channel.name.clone(), if channel.own_logo { channel.logo.clone() } else { String::new() }, title)
    });
    let Some((name, logo, title)) = found else { return };
    *ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id.to_owned());
    let live = ui.global::<crate::Live>();
    live.set_current(id.into());
    live.set_told_channel(name.as_str().into());
    live.set_told_logo(image_cache::wanted(image_cache::Size::Icon, &logo));
    live.set_told_title(title.into());
    live.set_told(live.get_told() + 1);
    ui.set_player_heading(name.as_str().into());
    ui.set_player_title(name.into());
    programme(ui);
    let weak = ui.as_weak();
    FLIPPING.with_borrow_mut(|flipping| {
        flipping.to = Some((id.to_owned(), kind.to_owned()));
        flipping.timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(260), move || {
            let (to, controls) = FLIPPING.with_borrow_mut(|flipping| (flipping.to.take(), flipping.controls.clone()));
            let (Some(ui), Some((id, kind)), Some((runtime, navigation))) = (weak.upgrade(), to, controls) else { return };
            if ui.get_show_player() {
                OPENED.set(id.clone());
                crate::models::details::instead(&ui, &runtime, &navigation, &id, &kind, None);
                stays_away(&ui, id);
            }
        });
    });
}

/// Another channel is chosen than the one whose picture is there.
pub fn on_the_way() -> bool {
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    on.is_some_and(|on| FLIPPING.with_borrow(|flipping| !flipping.played.is_empty() && flipping.played != on))
}

/// Whether it is a channel that is watched.
pub fn is_on() -> bool {
    ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_some()
}

/// A picture that stands still: after this long the channel's next source is tried.
const STUCK: std::time::Duration = std::time::Duration::from_secs(12);

/// (Every other second, for somebody who watches a channel.)
fn look_at_it(ui: &MainWindow) {
    thread_local! { static SINCE: Cell<Option<Instant>> = const { Cell::new(None) }; }
    let stands = ui.get_show_player() && ui.get_player_live() && ui.get_player_has_video_frame() && ui.get_player_buffering() && !ui.get_player_paused();
    if !stands {
        SINCE.set(None);
        return;
    }
    let since = SINCE.get().unwrap_or_else(Instant::now);
    SINCE.set(Some(since));
    if since.elapsed() > STUCK {
        SINCE.set(None);
        tracing::info!("the channel stands still: its next source");
        ui.invoke_player_source_failed("The channel stopped sending.".into(), false);
    }
}

/// When the channel's source stopped last.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Another source has its own first time.
pub fn starts_anew() {
    *LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// The channel that is watched stopped. How long the same source lasted since the last time, if there was one.
pub fn lasted() -> Option<std::time::Duration> {
    LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).replace(Instant::now()).map(|last| last.elapsed())
}

/// Whether the same source is worth another try: one that holds for a minute is fine, and one that has nobody to take
/// its place may drop more often. (Not again and again: then it is really over.)
pub fn once_more(lasted: Option<std::time::Duration>, alone: bool) -> bool {
    lasted.is_none_or(|lasted| lasted.as_secs() >= if alone { 12 } else { 60 })
}

/// Says so when a channel turns out to have nothing to play, and goes back to the one that is still there.
fn stays_away(ui: &MainWindow, id: String) {
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(14), move || {
        let Some(ui) = weak.upgrade() else { return };
        let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let (played, controls) = FLIPPING.with_borrow(|flipping| (flipping.played.clone(), flipping.controls.clone()));
        if !ui.get_show_player() || on.as_ref() != Some(&id) || played == id {
            return;
        }
        let name = |id: &str| state().channels.iter().find(|channel| channel.id == id).map(|channel| channel.name.clone());
        let (Some(there), Some(gone), Some((_, navigation))) = (name(&played), name(&id), controls) else { return };
        ui.set_detail_asked(false);
        navigation.instead(&played);
        OPENED.set(played.clone());
        *ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(played.clone());
        ui.global::<crate::Live>().set_current(played.into());
        ui.set_player_heading(there.as_str().into());
        ui.set_player_title(there.into());
        programme(&ui);
        say(&ui, format!("{gone} Isn’t Sending Right Now"));
    });
}

/// A few words over the picture, for a moment.
fn say(ui: &MainWindow, words: String) {
    let words: slint::SharedString = words.into();
    ui.set_player_status_message(words.clone());
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(4), move || {
        if let Some(ui) = weak.upgrade().filter(|ui| ui.get_player_status_message() == words) {
            ui.set_player_status_message("".into());
        }
    });
}

/// The guide at the foot of the player comes or goes.
pub fn mini(ui: &MainWindow, out: bool) {
    let live = ui.global::<crate::Live>();
    if out {
        FLIPPING.with_borrow_mut(|flipping| flipping.kind.clear());
        fill(ui, true);
    } else {
        live.set_adding(false);
    }
    if live.get_mini() != out {
        live.set_mini(out);
        ui.invoke_player_activity();
    }
}

/// What it shows: what is on now on the channels of one kind.
fn fill(ui: &MainWindow, anew: bool) {
    let live = ui.global::<crate::Live>();
    let (kind, recent) = FLIPPING.with_borrow(|flipping| (flipping.kind.clone(), flipping.recent.clone()));
    let state = state();
    let source = state.sources.get(state.at);
    let mut kinds = if state.order.is_empty() { chips(source, &state.channels) } else { state.order.clone() };
    kinds.truncate(14);
    if state.channels.iter().any(|channel| crate::live_kept::is_favorite(&channel.id)) {
        kinds.insert(0, FAVORITES.to_owned());
    }
    if recent.len() > 1 {
        kinds.insert(0, RECENT.to_owned());
    }
    kinds.insert(0, String::new());
    let now = Utc::now();
    let mut seen: Vec<&Channel> = match kind.as_str() {
        RECENT => recent.iter().filter_map(|id| state.channels.iter().find(|channel| channel.id == *id)).collect(),
        FAVORITES => state.channels.iter().filter(|channel| crate::live_kept::is_favorite(&channel.id)).collect(),
        "" => state.channels.iter().collect(),
        kind => state.channels.iter().filter(|channel| of_genre(channel, kind)).collect(),
    };
    seen.truncate(400);
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone().unwrap_or_default();
    let cards: Vec<LiveCard> = seen
        .iter()
        .map(|channel| {
            let logo = if channel.own_logo { channel.logo.as_str() } else { "" };
            let mut card = LiveCard {
                channel_id: channel.id.as_str().into(),
                media_type: channel.kind.as_str().into(),
                channel: channel.name.as_str().into(),
                title: channel.name.as_str().into(),
                note: "Live".into(),
                live: true,
                logo: image_cache::kept(image_cache::Size::Icon, logo),
                logo_url: logo.into(),
                ..Default::default()
            };
            if let Some(show) = channel.shows.iter().find(|show| show.from <= now && show.to > now) {
                let picture = super::channel::picture_of(show);
                card.title = show.title.as_str().into();
                card.note = remaining((show.to - now).num_minutes()).into();
                card.part = (now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32;
                card.picture = image_cache::kept(image_cache::Size::Wide, &picture);
                card.picture_url = picture.into();
                (card.a, card.b) = sides(show);
                if !card.a.name.is_empty() {
                    card.title = format!("{} – {}", card.a.name, card.b.name).into();
                }
            }
            card
        })
        .collect();
    let at = cards.iter().position(|card| card.channel_id == on.as_str()).unwrap_or(0);
    // (The pictures around it are asked for; the others when it gets there.)
    drop(state);
    if anew {
        FLIPPING.with_borrow_mut(|flipping| flipping.at = at);
    }
    live.set_mini_kinds(list(kinds.into_iter().map(Into::into).collect()));
    live.set_mini_kind(kind.into());
    if let Some(new) = keep(&live.get_mini_cards(), cards) {
        live.set_mini_cards(new);
    }
    go(ui, 0);
}

/// Another card is chosen with the keys.
fn go(ui: &MainWindow, by: i64) {
    let live = ui.global::<crate::Live>();
    let cards = live.get_mini_cards();
    let many = cards.row_count();
    if many == 0 {
        return;
    }
    let at = FLIPPING.with_borrow_mut(|flipping| {
        flipping.at = (flipping.at as i64 + by).rem_euclid(many as i64) as usize;
        flipping.at
    });
    for i in at.saturating_sub(7)..(at + 9).min(many) {
        if let Some(card) = cards.row_data(i) {
            image_cache::wanted(image_cache::Size::Wide, &card.picture_url);
            image_cache::wanted(image_cache::Size::Icon, &card.logo_url);
        }
    }
    live.set_mini_at(at as i32);
}

/// The guide comes out to choose a channel beside this one.
fn more(ui: &MainWindow) {
    mini(ui, true);
    ui.global::<crate::Live>().set_adding(true);
}

/// Only this one of the several is left, and fills the screen.
fn only(ui: &MainWindow, which: i32) {
    let cell = usize::try_from(which - 1).ok().and_then(|at| ui.global::<crate::Live>().get_cells().row_data(at));
    super::several::clear(ui);
    if let Some(cell) = cell {
        tune(ui, &cell.id, &cell.kind);
    }
}

/// The keys while there are several channels at once.
fn among(ui: &MainWindow, key: &str, down: bool) -> bool {
    let live = ui.global::<crate::Live>();
    let (many, heard) = (live.get_cells().row_count() as i32 + 1, live.get_heard());
    let to = |by: i32| super::several::hear(ui, (heard + by).rem_euclid(many) as usize);
    let ours = matches!(key, "arrow-left" | "arrow-right" | "arrow-up" | "arrow-down" | "enter" | "escape" | "backspace" | "delete" | "g" | "v" | "page-up" | "page-down" | "m");
    if !ours || !down {
        return ours;
    }
    match key {
        "arrow-left" => to(-1),
        "arrow-right" => to(1),
        "arrow-up" => to(if many == 4 { -2 } else { -1 }),
        "arrow-down" => to(if many == 4 { 2 } else { 1 }),
        "enter" | "escape" => only(ui, heard),
        "backspace" | "delete" if heard > 0 => super::several::remove(ui, heard as usize - 1),
        "g" | "v" if many < 4 => more(ui),
        _ => {}
    }
    true
}

/// The keys of somebody who watches a channel. Returns whether it was one of them.
pub fn key(ui: &MainWindow, key: &str, down: bool) -> bool {
    if !ui.get_player_live() || ui.get_player_pip_active() || row().1.is_none() {
        return false;
    }
    let live = ui.global::<crate::Live>();
    let open = live.get_mini();
    if !open && super::several::on(ui) {
        return among(ui, key, down);
    }
    let ours = match key {
        "arrow-up" | "arrow-down" | "page-up" | "page-down" | "backspace" | "g" | "v" => true,
        "arrow-left" | "arrow-right" | "enter" | "escape" => open,
        _ => false,
    };
    if !ours || !down {
        return ours;
    }
    match key {
        "g" => mini(ui, !open),
        "v" => more(ui),
        "arrow-left" => go(ui, -1),
        "arrow-right" => go(ui, 1),
        "enter" => {
            if let Some(card) = usize::try_from(live.get_mini_at()).ok().and_then(|at| live.get_mini_cards().row_data(at)) {
                tune(ui, &card.channel_id, &card.media_type);
            }
        }
        _ if open => mini(ui, false),
        "arrow-up" | "page-up" => flip(ui, -1),
        "arrow-down" | "page-down" => flip(ui, 1),
        "backspace" => last(ui),
        _ => {}
    }
    true
}

/// The channel that is being watched, if it is one.
static ON: Mutex<Option<String>> = Mutex::new(None);

/// Something else plays now: a channel, or not.
pub fn playing(ui: &MainWindow, channel: Option<&str>) {
    // (Another source of the same channel leaves the others beside it alone.)
    if channel.is_none_or(|channel| FLIPPING.with_borrow(|flipping| flipping.played != channel)) {
        super::several::clear(ui);
    }
    FLIPPING.with_borrow_mut(|flipping| flipping.again.clear());
    // (A programme from its beginning is a film like any other.)
    let channel = channel.filter(|id| {
        let state = state();
        state.channels.iter().any(|channel| channel.id == *id) || !state.channels.iter().any(|channel| channel.shows.iter().any(|show| show.id == *id))
    });
    *ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = channel.map(str::to_owned);
    ui.set_player_live(channel.is_some());
    if let Some(channel) = channel {
        FLIPPING.with_borrow_mut(|flipping| {
            channel.clone_into(&mut flipping.played);
            flipping.recent.retain(|id| id != channel);
            flipping.recent.insert(0, channel.to_owned());
            flipping.recent.truncate(12);
        });
        ui.global::<crate::Live>().set_current(channel.into());
        // (Only a channel of the guide has others beside it.)
        if row().1.is_some() { fill(ui, true) } else { ui.global::<crate::Live>().set_mini_kinds(ModelRc::default()) }
    }
    programme(ui);
}

/// What the channel shows at this moment, where the player says what is on.
fn programme(ui: &MainWindow) {
    let on = ON.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let Some(on) = on else { return };
    let now = Utc::now();
    let is_on = |show: &Show| show.from <= now && show.to > now;
    // (Opened from elsewhere, its own page knows.)
    let show = shows_of(&on).into_iter().find(is_on).or_else(|| super::channel::shows_of(&on).into_iter().find(is_on));
    // (Only an add-on that keeps its programmes gives them numbers of their own.)
    let again = show.as_ref().map(|show| show.id.clone()).filter(|id| *id != on && !FLIPPING.with_borrow(|flipping| flipping.never.contains(id))).unwrap_or_default();
    ui.global::<crate::Live>().set_again(again.into());
    let (title, from, to, part) = show.map_or_else(Default::default, |show| {
        let part = (now - show.from).num_seconds() as f32 / (show.to - show.from).num_seconds().max(1) as f32;
        (show.title, clock(show.from), clock(show.to), part)
    });
    ui.set_player_line(title.into());
    ui.set_player_live_from(from.into());
    ui.set_player_live_to(to.into());
    ui.set_player_live_part(part);
}

/// What is known of a channel's programmes, if it was in the guide.
pub fn shows_of(id: &str) -> Vec<Show> {
    state().channels.iter().find(|channel| channel.id == id).map(|channel| channel.shows.clone()).unwrap_or_default()
}

/// Pictures that have come.
pub fn patch(ui: &MainWindow, wide: &HashMap<&str, slint::Image>, icons: &HashMap<&str, slint::Image>, broad: &HashMap<&str, slint::Image>, full: &HashMap<&str, slint::Image>) -> usize {
    let mut updated = super::channel::patch(ui, wide);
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
    let live = ui.global::<crate::Live>();
    for cards in [live.get_on(), live.get_sports(), live.get_more(), live.get_films(), live.get_soon(), live.get_mini_cards()] {
        for i in 0..cards.row_count() {
            let Some(mut card) = cards.row_data(i) else { continue };
            if let Some(picture) = wide.get(card.picture_url.as_str()) {
                card.picture = picture.clone();
                cards.set_row_data(i, card);
                updated += 1;
            }
        }
    }
    let banner = live.get_banner();
    for i in 0..banner.row_count() {
        let Some(mut card) = banner.row_data(i) else { continue };
        let sharp = full.get(card.sharp_url.as_str());
        if let Some(picture) = sharp.or(full.get(card.picture_url.as_str()).filter(|_| card.picture.size().width == 0)) {
            card.picture = picture.clone();
            banner.set_row_data(i, card);
            updated += 1;
        }
    }
    let mut pick = live.get_pick();
    let (picture, logo) = (broad.get(pick.show.picture_url.as_str()), icons.get(pick.logo_url.as_str()));
    if picture.is_some() || logo.is_some() {
        if let Some(picture) = picture {
            pick.show.picture = picture.clone();
        }
        if let Some(logo) = logo {
            pick.logo = logo.clone();
        }
        live.set_pick(pick);
        updated += 1;
    }
    let channels = ui.get_live_channels();
    for i in 0..channels.row_count() {
        let Some(mut channel) = channels.row_data(i) else { continue };
        if !broad.is_empty() {
            for at in 0..channel.shows.row_count() {
                let Some(mut show) = channel.shows.row_data(at) else { continue };
                if let Some(picture) = broad.get(show.picture_url.as_str()).filter(|_| show.live) {
                    show.picture = picture.clone();
                    channel.shows.set_row_data(at, show);
                    updated += 1;
                }
            }
        }
        if let Some(logo) = icons.get(channel.logo_url.as_str()) {
            channel.logo = logo.clone();
            channels.set_row_data(i, channel);
            updated += 1;
        }
    }
    updated
}
