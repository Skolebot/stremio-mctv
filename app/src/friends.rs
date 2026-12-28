//! Friends: what they thought of films, on Home and on a title's page. Each profile says who it is on
//! Trakt and Letterboxd; whom it follows on Trakt is known from there, on Letterboxd one says it
//! here. The other profiles of the account are friends too. (`friend_ratings.rs` does the asking.)
//!
//! Who is who goes along to other PCs with the main Stremio account: as one entry in its library that is
//! marked as removed, so that no app shows it, with the names in its title. Ratings aren't in it.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use chrono::{DateTime, Utc};
use core_env::DesktopEnv;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use stremio_core::{runtime::Runtime, types::library::LibraryItem};

use crate::{
    AppModel, FriendRating, Friends, MainWindow, MediaCardItem,
    friend_ratings::{self as ratings, Person, Pick, Rated, Trouble},
    image_cache::{self, Size},
    profiles,
};

/// This app's name at Trakt. (Not a secret. Without one, Trakt isn't offered.)
const KEY: &str = include_str!("../trakt-client-id.txt");
const LINKS: &str = "friend-links";
const KNOWN: &str = "friend-film-ids";
/// Ratings don't change by the minute, and both sites are shared with everybody.
const FRESH: chrono::Duration = chrono::Duration::hours(6);
/// Somebody couldn't be asked: sooner, then.
const AGAIN: chrono::Duration = chrono::Duration::minutes(15);
const MOST_FRIENDS: usize = 40;
const ON_HOME: usize = 24;
/// The number of the row among Home's, which add-ons count from nought.
pub const ROW: i32 = -2;

/// Who somebody is elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Links {
    trakt: String,
    letterboxd: String,
    /// Whom they follow on Letterboxd, which doesn't tell.
    follows: Vec<String>,
    /// Not on Home.
    away: bool,
    /// When this was said, in milliseconds: of two PCs the later one is right. (So what's taken away stays here, empty.)
    at: i64,
}

impl Links {
    fn anybody(&self) -> bool {
        !(self.trakt.is_empty() && self.letterboxd.is_empty() && self.follows.is_empty())
    }
    /// A change, later than what was there even if this PC's clock is behind.
    fn touch(&mut self) {
        self.at = Utc::now().timestamp_millis().max(self.at + 1);
    }
}

/// Takes over what is newer. Says whether something was.
fn merge(here: &mut BTreeMap<String, Links>, there: &BTreeMap<String, Links>) -> bool {
    let mut new = false;
    for (who, links) in there {
        if here.get(who).is_none_or(|old| old.at < links.at) {
            here.insert(who.clone(), links.clone());
            new = true;
        }
    }
    new
}

/// What was heard last.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Heard {
    at: Option<DateTime<Utc>>,
    people: Vec<Person>,
    /// What this profile has rated itself.
    own: Vec<Rated>,
    /// Who was linked to whom then: with others it's out of date at once.
    linked: BTreeMap<String, Links>,
    /// How it was read. (What an older version left lacks the reviews.)
    form: u8,
}

const FORM: u8 = 1;

#[derive(Default)]
struct State {
    who: String,
    links: BTreeMap<String, Links>,
    heard: Heard,
    asking: Option<tokio::task::AbortHandle>,
    /// Counted up with each change: an answer to an older question is let go.
    turn: u64,
}

type App = Arc<Runtime<DesktopEnv, AppModel>>;

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
static HOME: OnceLock<(slint::Weak<MainWindow>, App)> = OnceLock::new();

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    fn own(&self) -> Links {
        self.links.get(&self.who).cloned().unwrap_or_default()
    }
}

fn me() -> String {
    state().who.clone()
}

async fn kept<T: serde::de::DeserializeOwned + Default>(place: &str) -> T {
    let text = match profiles::active_profile_id().await {
        Ok(local) => profiles::setting(&local, place).await.ok().flatten(),
        Err(_) => None,
    };
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

async fn keep(place: &str, what: &impl Serialize) {
    let Ok(text) = serde_json::to_string(what) else { return };
    if let Ok(local) = profiles::active_profile_id().await
        && let Err(error) = profiles::set_setting(&local, place, &text).await
    {
        tracing::warn!(%error, "could not keep what friends said");
    }
}

/// Another profile is open.
pub async fn load(who: &str) {
    let links: BTreeMap<String, Links> = kept(LINKS).await;
    let heard: Heard = kept(&format!("friends:{who}")).await;
    {
        let mut state = state();
        if let Some(asking) = state.asking.take() {
            asking.abort();
        }
        *state = State { who: who.to_owned(), links, heard, asking: None, turn: state.turn + 1 };
    }
    draw();
    look(false);
    tokio::spawn(share());
}

/// Everything that shows friends, again.
fn draw() {
    let Some((ui, runtime)) = HOME.get() else { return };
    let runtime = runtime.clone();
    let _ = ui.upgrade_in_event_loop(move |ui| {
        settings(&ui);
        crate::models::board::again(&ui, &runtime);
        title(&ui, &ui.get_detail_id());
    });
}

/// Asks everybody anew, if it's time. (At once, if somebody was added.)
pub fn look(now: bool) {
    let mut state = state();
    let fresh = state.heard.at.is_some_and(|at| Utc::now() - at < FRESH) && state.heard.linked == state.links && state.heard.form == FORM;
    if fresh && !now {
        return;
    }
    // (A round for what it was before is of no use to anybody.)
    if let Some(asking) = state.asking.take() {
        asking.abort();
    }
    state.turn += 1;
    let (who, links, before, turn) = (state.who.clone(), state.links.clone(), state.heard.clone(), state.turn);
    let nobody = !links.values().any(Links::anybody);
    if nobody {
        state.heard = Heard { at: Some(Utc::now()), linked: state.links.clone(), form: FORM, ..Heard::default() };
    }
    let asking = tokio::spawn(async move {
        let place = format!("friends:{who}");
        if nobody {
            say(|friends| friends.set_busy(false));
            keep(&place, &Heard::default()).await;
            return draw();
        }
        // (After everything that the start itself needs.)
        tokio::time::sleep(Duration::from_secs(if now { 0 } else { 8 })).await;
        say(|friends| friends.set_busy(true));
        let started = std::time::Instant::now();
        let mut round = Round { client: ratings::client().ok(), known: kept(KNOWN).await, troubles: 0, later: false };
        let heard = round.ask(&who, links, before).await;
        say(|friends| friends.set_busy(false));
        {
            let mut state = self::state();
            if state.turn != turn {
                return;
            }
            state.heard = heard.clone();
        }
        tracing::info!(friends = heard.people.len(), titles = heard.people.iter().map(|one| one.rated.len()).sum::<usize>(), troubles = round.troubles, elapsed_ms = started.elapsed().as_millis(), "friends were asked what they thought");
        draw();
        keep(KNOWN, &round.known).await;
        keep(&place, &heard).await;
    });
    state.asking = Some(asking.abort_handle());
}

fn say(what: impl FnOnce(&Friends<'_>) + Send + 'static) {
    if let Some((ui, _)) = HOME.get() {
        let _ = ui.upgrade_in_event_loop(move |ui| what(&ui.global::<Friends>()));
    }
}

/// One time of asking everybody.
struct Round {
    client: Option<reqwest::Client>,
    /// Letterboxd's films by TMDB's number, and what IMDb calls them.
    known: HashMap<String, String>,
    troubles: usize,
    /// Somebody was only out of reach: what they said before still holds, and they're asked again soon.
    later: bool,
}

impl Round {
    /// The answer, or nothing. Says whether that is for good: a member who is gone, or hides.
    fn got<T: Default>(&mut self, answer: Result<T, Trouble>) -> (T, bool) {
        match answer {
            Ok(answer) => (answer, true),
            Err(trouble) => {
                self.troubles += 1;
                let gone = matches!(trouble, Trouble::Unknown | Trouble::Hidden);
                self.later |= !gone;
                tracing::info!(?trouble, "a friend can't be asked");
                (T::default(), gone)
            }
        }
    }

    /// Everything one person has rated, wherever they do that. `before`: what was known of it.
    async fn of(&mut self, links: &Links, before: &[Rated]) -> Vec<Rated> {
        let Some(client) = self.client.clone() else { return before.to_vec() };
        let mut rated = Vec::new();
        let mut whole = true;
        if !key().is_empty() && !links.trakt.is_empty() {
            let answer = ratings::trakt_ratings(&client, key(), &links.trakt).await;
            let (some, sure) = self.got(answer);
            rated.extend(some);
            whole &= sure;
        }
        if !links.letterboxd.is_empty() {
            let answer = ratings::letterboxd(&client, &links.letterboxd, &mut self.known).await;
            let (some, sure) = self.got(answer);
            rated.extend(some.rated);
            whole &= sure;
        }
        if !whole {
            rated.extend_from_slice(before);
        }
        rated
    }

    async fn ask(&mut self, who: &str, linked: BTreeMap<String, Links>, before: Heard) -> Heard {
        let said_before = |id: &str| before.people.iter().find(|one| one.id == id);
        let mine = linked.get(who).cloned().unwrap_or_default();
        // (Another name now: what the old one rated isn't one's own.)
        let same = before.linked.get(who).is_some_and(|old| old.trakt == mine.trakt && old.letterboxd == mine.letterboxd);
        let own = self.of(&mine, if same { &before.own } else { &[] }).await;
        let mut people = Vec::new();
        // The ones on this PC first.
        let household = crate::stremio_profiles::people();
        for (id, links) in linked.iter().filter(|(id, links)| *id != who && !(links.trakt.is_empty() && links.letterboxd.is_empty())) {
            let Some((_, name, picture)) = household.iter().find(|(other, ..)| other == id) else { continue };
            let place = format!("profile:{id}");
            let known = if before.linked.get(id) == Some(links) { said_before(&place).map(|one| one.rated.clone()).unwrap_or_default() } else { Vec::new() };
            people.push(Person { name: name.clone(), picture: picture.clone(), rated: self.of(links, &known).await, id: place });
        }
        if let Some(client) = self.client.clone() {
            if !key().is_empty() && !mine.trakt.is_empty() {
                let answer = ratings::trakt_following(&client, key(), &mine.trakt).await;
                let (mut friends, sure) = self.got(answer);
                if !sure && same {
                    friends = before.people.iter().filter(|one| one.id.starts_with("trakt:")).cloned().collect();
                }
                friends.truncate(MOST_FRIENDS);
                let mut busy = !sure;
                for mut friend in friends {
                    if !busy {
                        let slug = friend.id.trim_start_matches("trakt:").to_owned();
                        let answer = ratings::trakt_ratings(&client, key(), &slug).await;
                        // (Everybody has to wait then: the rest is for next time.)
                        busy = matches!(answer, Err(Trouble::Busy(_)));
                        let (rated, sure) = self.got(answer);
                        friend.rated = if sure { rated } else { said_before(&friend.id).map(|one| one.rated.clone()).unwrap_or_default() };
                    } else if friend.rated.is_empty() {
                        friend.rated = said_before(&friend.id).map(|one| one.rated.clone()).unwrap_or_default();
                    }
                    people.push(friend);
                }
            }
            for name in mine.follows.iter().take(MOST_FRIENDS) {
                let answer = ratings::letterboxd(&client, name, &mut self.known).await;
                let (friend, sure) = self.got(answer);
                match said_before(&format!("letterboxd:{name}")) {
                    Some(old) if !sure => people.push(old.clone()),
                    _ => people.push(friend),
                }
            }
        }
        people.retain(|one| !one.rated.is_empty());
        let now = Utc::now();
        Heard { at: Some(if self.later { now - FRESH + AGAIN } else { now }), people, own, linked, form: FORM }
    }
}

fn key() -> &'static str {
    KEY.trim()
}

/// Counted up when the row on Home may have changed.
pub fn turn() -> u64 {
    state().turn
}

/// The row on Home: what friends liked and one hasn't seen.
pub fn cards(model: &AppModel) -> Vec<MediaCardItem> {
    let state = state();
    if state.own().away || state.heard.people.is_empty() {
        return Vec::new();
    }
    let mut seen: HashSet<String> = state.heard.own.iter().map(|rated| rated.imdb.clone()).collect();
    seen.extend(model.ctx.library.items.values().filter(|item| item.watched() || item.state.time_offset > 0).map(|item| item.id.clone()));
    ratings::picks(&state.heard.people, &seen, Utc::now(), ON_HOME).into_iter().filter_map(|pick| card(&state.heard.people, pick)).collect()
}

fn card(people: &[Person], pick: Pick) -> Option<MediaCardItem> {
    let (first, stars) = pick.from.first().copied()?;
    let friend = people.get(first)?;
    let poster = crate::models::board::metahub_picture("poster", &pick.imdb).unwrap_or_default();
    Some(MediaCardItem {
        id: pick.imdb.as_str().into(),
        media_type: pick.kind.as_str().into(),
        title: pick.title.as_str().into(),
        poster: image_cache::kept(Size::Card, &poster),
        poster_url: poster.into(),
        friend: friend.name.as_str().into(),
        friend_letter: letter(&friend.name),
        friend_stars: stars,
        friend_more: i32::try_from(pick.from.len() - 1).unwrap_or_default(),
        friend_picture: face(&friend.picture),
        friend_picture_url: friend.picture.as_str().into(),
        ..Default::default()
    })
}

fn letter(name: &str) -> slint::SharedString {
    name.chars().next().map(|first| first.to_uppercase().to_string()).unwrap_or_default().into()
}

fn face(link: &str) -> slint::Image {
    if link.is_empty() { slint::Image::default() } else { image_cache::wanted(Size::Card, link) }
}

/// What friends say about the title whose page is open.
pub fn title(ui: &MainWindow, id: &str) {
    let (said, reviews): (Vec<FriendRating>, Vec<FriendRating>) = {
        let state = state();
        let mut said: Vec<_> = ratings::each_once(&state.heard.people)
            .into_iter()
            .filter_map(|same| {
                // (Somebody may be on both sites: the stars from one, the words from the other.)
                let about = || same.iter().flat_map(|friend| &friend.rated).filter(|rated| !id.is_empty() && rated.imdb == id);
                let mut one = about().filter(|rated| rated.stars > 0.0).max_by_key(|rated| rated.when).or_else(|| about().next())?.clone();
                if let Some(written) = about().filter(|rated| !rated.said.is_empty()).max_by_key(|rated| rated.when) {
                    (one.said, one.link, one.spoils) = (written.said.clone(), written.link.clone(), written.spoils);
                }
                let friend = same.iter().find(|friend| !friend.picture.is_empty()).unwrap_or(&same[0]);
                Some((*friend, one))
            })
            .collect();
        said.sort_by(|a, b| b.1.stars.total_cmp(&a.1.stars));
        let said: Vec<FriendRating> = said
            .into_iter()
            .map(|(friend, rated)| FriendRating {
                name: friend.name.as_str().into(),
                letter: letter(&friend.name),
                stars: rated.stars,
                picture: face(&friend.picture),
                picture_url: friend.picture.as_str().into(),
                said: rated.said.into(),
                link: rated.link.into(),
                spoils: rated.spoils,
            })
            .collect();
        let reviews = said.iter().filter(|one| !one.said.is_empty()).take(12).cloned().collect();
        (said.into_iter().take(8).collect(), reviews)
    };
    let friends = ui.global::<Friends>();
    if said.is_empty() && friends.get_said().row_count() == 0 {
        return;
    }
    friends.set_said(ModelRc::new(VecModel::from(said)));
    friends.set_reviews(ModelRc::new(VecModel::from(reviews)));
}

/// Pictures have come: is one of them a friend's?
pub fn pictures_came(ui: &MainWindow, links: &[String]) {
    let said = ui.global::<Friends>().get_said();
    if said.iter().any(|one| !one.picture_url.is_empty() && links.iter().any(|link| link.contains(one.picture_url.as_str()))) {
        title(ui, &ui.get_detail_id());
    }
}

/// The part of Settings.
fn settings(ui: &MainWindow) {
    let own = state().own();
    let friends = ui.global::<Friends>();
    friends.set_has_trakt(!key().is_empty());
    friends.set_trakt(own.trakt.into());
    friends.set_letterboxd(own.letterboxd.into());
    friends.set_follows(ModelRc::new(VecModel::from(own.follows.into_iter().map(Into::into).collect::<Vec<slint::SharedString>>())));
    friends.set_shown(!own.away);
}

/// (`who`: a name is looked up for a while, and somebody else may be there by then.)
fn change(who: &str, with: impl FnOnce(&mut Links)) {
    let links = {
        let mut state = state();
        let own = state.links.entry(who.to_owned()).or_default();
        with(own);
        own.touch();
        state.links.clone()
    };
    tokio::spawn(async move {
        keep(LINKS, &links).await;
        share().await;
    });
}

const SHARED: &str = "stremio-tv-friends";

/// The entry in the account's library. Made by Stremio's own rules: one that breaks them would break the library.
fn entry(links: &BTreeMap<String, Links>) -> Option<LibraryItem> {
    Some(LibraryItem {
        id: SHARED.to_owned(),
        name: serde_json::to_string(links).ok()?,
        r#type: "other".to_owned(),
        poster: None,
        poster_shape: Default::default(),
        removed: true,
        temp: false,
        ctime: Some(Utc::now()),
        mtime: Utc::now(),
        state: Default::default(),
        behavior_hints: Default::default(),
    })
}

/// Brings this PC and the account to the same, both ways.
pub async fn share() {
    // One after the other: the second then sees what the first has changed.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let Some((_, runtime)) = HOME.get() else { return };
    let Some((account, key)) = crate::stremio_profiles::main_account(runtime) else { return };
    let there = match crate::stremio_profiles::library_entry(&key, SHARED).await {
        Ok(entry) => entry,
        Err(why) => return tracing::info!(%why, "the account doesn't say who the friends are"),
    };
    let there: BTreeMap<String, Links> = there.and_then(|name| serde_json::from_str(&name).ok()).unwrap_or_default();
    // (Signed in as somebody else meanwhile? Then it's none of their business.)
    if crate::stremio_profiles::main_account(runtime).is_none_or(|(now, _)| now != account) {
        return;
    }
    let (links, ours, new) = {
        let mut state = state();
        let new = merge(&mut state.links, &there);
        // Only who is on this account: this PC may know others.
        let ours: BTreeMap<String, Links> = state.links.iter().filter(|(who, links)| account.contains(*who) && links.at > 0).map(|(who, links)| (who.clone(), links.clone())).collect();
        (state.links.clone(), ours, new)
    };
    if new {
        keep(LINKS, &links).await;
        draw();
        look(false);
    }
    let mut all = there.clone();
    if merge(&mut all, &ours)
        && let Some(entry) = entry(&all)
        && let Err(why) = crate::stremio_profiles::save_library_entry(&key, &entry).await
    {
        return tracing::info!(%why, "the account couldn't be told who the friends are");
    }
    tracing::info!(profiles = all.len(), new, "who is who is the same on every PC");
}

/// Where somebody is a member.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Trakt,
    Letterboxd,
}

/// Whether there is such a member, in words if not.
async fn member(place: Place, name: &str) -> Result<(), String> {
    let site = if place == Place::Trakt { "Trakt" } else { "Letterboxd" };
    let client = ratings::client().map_err(|_| "This didn’t work. Try again later.".to_owned())?;
    let answer = match place {
        Place::Trakt => ratings::trakt_profile(&client, key(), name).await.map(|_| ()),
        // (Nothing is looked up for it now: that comes when everybody is asked.)
        Place::Letterboxd => ratings::letterboxd_member(&client, name).await.map(|_| ()),
    };
    answer.map_err(|trouble| match trouble {
        Trouble::Unknown => format!("{site} has nobody by that name."),
        Trouble::Hidden => format!("That {site} profile is private. It has to be public."),
        Trouble::Busy(_) => format!("{site} is busy. Try again in a few minutes."),
        Trouble::Off(_) => format!("{site} doesn’t answer right now."),
    })
}

pub fn setup(ui: &MainWindow, runtime: &App) {
    let _ = HOME.set((ui.as_weak(), runtime.clone()));
    let friends = ui.global::<Friends>();
    friends.on_be_trakt(|typed| be(Place::Trakt, typed.as_str()));
    friends.on_be_letterboxd(|typed| be(Place::Letterboxd, typed.as_str()));
    friends.on_follow(|typed| {
        let name = ratings::tidy_name(typed.as_str());
        if name.is_empty() {
            return say(|friends| friends.set_follow_note("That can’t be a name on Letterboxd.".into()));
        }
        if state().own().follows.contains(&name) {
            return say(|friends| friends.set_follow_note("Already there.".into()));
        }
        let who = me();
        tokio::spawn(async move {
            say(|friends| friends.set_busy(true));
            let answer = member(Place::Letterboxd, &name).await;
            say(|friends| friends.set_busy(false));
            match answer {
                Ok(()) => {
                    change(&who, |links| links.follows.push(name));
                    say(|friends| {
                        friends.set_follow_note(Default::default());
                        friends.set_typed(Default::default());
                    });
                    draw();
                    look(true);
                }
                Err(words) => say(move |friends| friends.set_follow_note(words.into())),
            }
        });
    });
    friends.on_unfollow(|name| {
        change(&me(), |links| links.follows.retain(|other| *other != name.as_str()));
        draw();
        look(true);
    });
    friends.on_read_there(|link| {
        if !link.is_empty()
            && let Err(error) = open::that_detached(link.as_str())
        {
            tracing::warn!(%error, "the review's page could not be opened");
        }
    });
    friends.on_show(|shown| {
        change(&me(), |links| links.away = !shown);
        draw();
    });
    settings(ui);
    // (The app may stay open for days.)
    tokio::spawn(async {
        let mut clock = tokio::time::interval(Duration::from_secs(10 * 60));
        clock.tick().await;
        loop {
            clock.tick().await;
            share().await;
            look(false);
        }
    });
}

fn be(place: Place, typed: &str) {
    fn note(place: Place, words: String) {
        say(move |friends| if place == Place::Trakt { friends.set_trakt_note(words.into()) } else { friends.set_letterboxd_note(words.into()) });
    }
    fn set(who: &str, place: Place, name: String) {
        change(who, |links| if place == Place::Trakt { links.trakt = name } else { links.letterboxd = name });
        note(place, String::new());
        draw();
        look(true);
    }
    // Nothing: it's taken away again.
    if typed.trim().is_empty() {
        return set(&me(), place, String::new());
    }
    let name = ratings::tidy_name(typed);
    if name.is_empty() {
        return note(place, "That can’t be a name there.".to_owned());
    }
    let who = me();
    tokio::spawn(async move {
        say(|friends| friends.set_busy(true));
        let answer = member(place, &name).await;
        say(|friends| friends.set_busy(false));
        match answer {
            Ok(()) => set(&who, place, name),
            Err(words) => note(place, words),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(letterboxd: &str, at: i64) -> Links {
        Links { letterboxd: letterboxd.to_owned(), at, ..Links::default() }
    }

    #[test]
    fn the_later_word_counts_whichever_pc_it_was_said_on() {
        let mut here = BTreeMap::from([("a".to_owned(), links("anna", 5)), ("b".to_owned(), links("ben", 5))]);
        let there = BTreeMap::from([("a".to_owned(), links("", 9)), ("b".to_owned(), links("old", 2)), ("c".to_owned(), links("cleo", 1))]);
        assert!(merge(&mut here, &there));
        assert_eq!(here["a"], links("", 9));
        assert_eq!(here["b"], links("ben", 5));
        assert_eq!(here["c"], links("cleo", 1));
        assert!(!merge(&mut here, &there));
    }

    #[test]
    fn the_accounts_entry_is_one_no_app_shows() {
        let all = BTreeMap::from([("a".to_owned(), links("anna", 5))]);
        let entry = entry(&all).unwrap();
        let back: LibraryItem = serde_json::from_value(serde_json::to_value(&entry).unwrap()).unwrap();
        assert!(back.removed && !back.temp && !back.is_in_continue_watching() && !back.should_pull_notifications());
        assert_eq!(serde_json::from_str::<BTreeMap<String, Links>>(&back.name).unwrap(), all);
    }
}
