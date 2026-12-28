//! Friends: what they thought of films, for Home and a title's page. Each profile says who it is on Trakt
//! and Letterboxd; whom it follows on Trakt is known from there, on Letterboxd one says it here. The other
//! profiles of the account are friends too. (`friend_ratings.rs` does the asking. As `app/src/friends.rs`
//! of the PC app does it, without the drawing.)
//!
//! Who is who goes along to PCs and other TVs with the main Stremio account: as one entry in its library that
//! is marked as removed, so that no app shows it, with the names in its title. Ratings aren't in it.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        LazyLock, Mutex, MutexGuard, Once, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, Utc};
use futures::future::{AbortHandle, abortable};
use serde::{Deserialize, Serialize};
use stremio_core::types::library::LibraryItem;

use crate::{
    app, env,
    friend_ratings::{self as ratings, Person, Rated, Trouble},
    profiles, store,
};

/// This app's name at Trakt. (Not a secret. Without one, Trakt isn't offered.)
const KEY: &str = include_str!("../../app/trakt-client-id.txt");
const LINKS: &str = "friend-links";
const KNOWN: &str = "friend-film-ids";
const SHARED: &str = "stremio-tv-friends";
/// Ratings don't change by the minute, and both sites are shared with everybody.
const FRESH: chrono::Duration = chrono::Duration::hours(6);
/// Somebody couldn't be asked: sooner, then.
const AGAIN: chrono::Duration = chrono::Duration::minutes(15);
const MOST_FRIENDS: usize = 40;
const MOST_SAID: usize = 12;
const FORM: u8 = 1;

/// Who somebody is elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Links {
    pub trakt: String,
    pub letterboxd: String,
    /// Whom they follow on Letterboxd, which doesn't tell.
    pub follows: Vec<String>,
    /// Not on Home.
    pub away: bool,
    /// When this was said, in milliseconds: of two devices the later one is right. (So what's taken away stays here, empty.)
    pub at: i64,
}

impl Links {
    fn anybody(&self) -> bool {
        !(self.trakt.is_empty() && self.letterboxd.is_empty() && self.follows.is_empty())
    }
    /// A change, later than what was there even if this TV's clock is behind.
    fn touch(&mut self) {
        self.at = Utc::now().timestamp_millis().max(self.at + 1);
    }
}

/// What one friend says about a title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub name: String,
    pub picture: String,
    pub stars: f32,
    pub said: String,
    pub spoils: bool,
}

/// A title friends liked, with who spoke best of it and how many more did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Liked {
    pub imdb: String,
    pub kind: String,
    pub title: String,
    pub name: String,
    pub picture: String,
    pub stars: f32,
    pub more: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Trakt,
    Letterboxd,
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

#[derive(Default)]
struct State {
    /// None: nobody's profile is open.
    who: Option<String>,
    links: BTreeMap<String, Links>,
    heard: Heard,
    asking: Option<AbortHandle>,
    /// Everybody is being asked.
    round: bool,
    /// Counted up with each change: an answer to an older question is let go.
    turn: u64,
}

impl State {
    fn own(&self) -> Links {
        self.who.as_ref().and_then(|who| self.links.get(who)).cloned().unwrap_or_default()
    }

    fn stop_asking(&mut self) {
        if let Some(asking) = self.asking.take() {
            asking.abort();
        }
        self.round = false;
        self.turn += 1;
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// Names that are being looked up.
static CHECKING: AtomicUsize = AtomicUsize::new(0);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn came() {
    app::later(|tv| tv.friends_came());
}

fn said(words: Result<(), String>) {
    app::later(move |tv| tv.friends_said(words));
}

/// A profile is open: what was kept for it, then whoever has to be asked.
pub fn opened(who: &str) {
    let links: BTreeMap<String, Links> = store::get(LINKS);
    let heard: Heard = store::get(&format!("friends:{who}"));
    {
        let mut state = state();
        state.stop_asking();
        (state.who, state.links, state.heard) = (Some(who.to_owned()), links, heard);
    }
    came();
    look(false);
    env::spawn(share());
    // (The app may stay open for days.)
    static CLOCK: Once = Once::new();
    CLOCK.call_once(|| {
        env::spawn(async {
            let mut clock = tokio::time::interval(Duration::from_secs(10 * 60));
            clock.tick().await;
            loop {
                clock.tick().await;
                share().await;
                look(false);
            }
        });
    });
}

/// Signed out.
pub fn closed() {
    {
        let mut state = state();
        state.stop_asking();
        (state.who, state.links, state.heard) = Default::default();
    }
    came();
}

/// Asks everybody anew, if it's time. (At once, if somebody was added.)
pub fn look(now: bool) {
    let mut state = state();
    let Some(who) = state.who.clone() else { return };
    let fresh = state.heard.at.is_some_and(|at| Utc::now() - at < FRESH) && state.heard.linked == state.links && state.heard.form == FORM;
    if fresh && !now {
        return;
    }
    // (A round for what it was before is of no use to anybody.)
    state.stop_asking();
    let (links, before, turn) = (state.links.clone(), state.heard.clone(), state.turn);
    let nobody = !links.values().any(Links::anybody);
    if nobody {
        state.heard = Heard { at: Some(Utc::now()), linked: links.clone(), form: FORM, ..Heard::default() };
    }
    let (asking, stop) = abortable(async move {
        let place = format!("friends:{who}");
        if nobody {
            store::put(&place, &Heard::default());
            return came();
        }
        // (After everything that the start itself needs.)
        tokio::time::sleep(Duration::from_secs(if now { 0 } else { 8 })).await;
        {
            let mut state = self::state();
            if state.turn != turn {
                return;
            }
            state.round = true;
        }
        came();
        let started = std::time::Instant::now();
        // The other profiles of the account.
        let household: Vec<(String, String, String)> =
            profiles::account().map(|account| account.people.iter().map(|one| (one.id.clone(), one.name.clone(), one.picture())).collect()).unwrap_or_default();
        let mut round = Round { client: ratings::client().ok(), known: store::get(KNOWN), troubles: 0, later: false };
        let heard = round.ask(&who, links, before, &household).await;
        {
            let mut state = self::state();
            if state.turn != turn {
                return;
            }
            (state.heard, state.round) = (heard.clone(), false);
        }
        let titles = heard.people.iter().map(|one| one.rated.len()).sum::<usize>();
        let (friends, troubles, elapsed_ms) = (heard.people.len(), round.troubles, started.elapsed().as_millis());
        tracing::info!(friends, titles, troubles, elapsed_ms, "friends were asked what they thought");
        came();
        store::put(KNOWN, &round.known);
        store::put(&place, &heard);
    });
    state.asking = Some(stop);
    env::spawn(async move {
        let _ = asking.await;
    });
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
        if has_trakt() && !links.trakt.is_empty() {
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

    /// `household`: who is on the account, their name and their picture.
    async fn ask(&mut self, who: &str, linked: BTreeMap<String, Links>, before: Heard, household: &[(String, String, String)]) -> Heard {
        let said_before = |id: &str| before.people.iter().find(|one| one.id == id);
        let mine = linked.get(who).cloned().unwrap_or_default();
        // (Another name now: what the old one rated isn't one's own.)
        let same = before.linked.get(who).is_some_and(|old| old.trakt == mine.trakt && old.letterboxd == mine.letterboxd);
        let own = self.of(&mine, if same { &before.own } else { &[] }).await;
        let mut people = Vec::new();
        // The ones on this account first.
        for (id, links) in linked.iter().filter(|(id, links)| *id != who && !(links.trakt.is_empty() && links.letterboxd.is_empty())) {
            let Some((_, name, picture)) = household.iter().find(|(other, ..)| other == id) else { continue };
            let place = format!("profile:{id}");
            let known = if before.linked.get(id) == Some(links) { said_before(&place).map(|one| one.rated.clone()).unwrap_or_default() } else { Vec::new() };
            people.push(Person { name: name.clone(), picture: picture.clone(), rated: self.of(links, &known).await, id: place });
        }
        if let Some(client) = self.client.clone() {
            if has_trakt() && !mine.trakt.is_empty() {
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
    // For trying it out on a computer: the pretended Trakt wants its own.
    #[cfg(debug_assertions)]
    {
        static OTHER: LazyLock<Option<String>> = LazyLock::new(|| std::env::var("TRAKT_KEY").ok());
        if let Some(other) = OTHER.as_deref() {
            return other;
        }
    }
    KEY.trim()
}

/// The open profile's.
pub fn own() -> Links {
    state().own()
}

/// Somebody is being asked.
pub fn busy() -> bool {
    state().round || CHECKING.load(Ordering::SeqCst) > 0
}

pub fn has_trakt() -> bool {
    !key().is_empty()
}

/// The row on Home: what friends liked and one hasn't seen.
pub fn liked(seen: &HashSet<String>, most: usize) -> Vec<Liked> {
    let state = state();
    if state.own().away {
        return Vec::new();
    }
    picked(&state.heard, seen, Utc::now(), most)
}

fn picked(heard: &Heard, seen: &HashSet<String>, now: DateTime<Utc>, most: usize) -> Vec<Liked> {
    if heard.people.is_empty() {
        return Vec::new();
    }
    let mut seen = seen.clone();
    seen.extend(heard.own.iter().map(|rated| rated.imdb.clone()));
    ratings::picks(&heard.people, &seen, now, most)
        .into_iter()
        .filter_map(|pick| {
            let (first, stars) = pick.from.first().copied()?;
            let friend = heard.people.get(first)?;
            let more = pick.from.len() - 1;
            Some(Liked { imdb: pick.imdb, kind: pick.kind, title: pick.title, name: friend.name.clone(), picture: friend.picture.clone(), stars, more })
        })
        .collect()
}

/// What friends say about a title, the most stars first.
pub fn about(imdb: &str) -> Vec<Said> {
    said_of(&state().heard.people, imdb)
}

fn said_of(people: &[Person], imdb: &str) -> Vec<Said> {
    let mut said: Vec<Said> = ratings::each_once(people)
        .into_iter()
        .filter_map(|same| {
            // (Somebody may be on both sites: the stars from one, the words from the other.)
            let about = || same.iter().flat_map(|friend| &friend.rated).filter(|rated| !imdb.is_empty() && rated.imdb == imdb);
            let one = about().filter(|rated| rated.stars > 0.0).max_by_key(|rated| rated.when).or_else(|| about().next())?;
            let written = about().filter(|rated| !rated.said.is_empty()).max_by_key(|rated| rated.when).unwrap_or(one);
            let friend = same.iter().find(|friend| !friend.picture.is_empty()).unwrap_or(&same[0]);
            Some(Said { name: friend.name.clone(), picture: friend.picture.clone(), stars: one.stars, said: written.said.clone(), spoils: written.spoils })
        })
        .collect();
    said.sort_by(|a, b| b.stars.total_cmp(&a.stars));
    said.truncate(MOST_SAID);
    said
}

/// Keeps a change and tells the account. False when nobody's profile is open any more.
/// (`who`: a name is looked up for a while, and somebody else may be there by then.)
fn change(who: &str, with: impl FnOnce(&mut Links)) -> bool {
    {
        let mut state = state();
        if state.who.is_none() {
            return false;
        }
        let own = state.links.entry(who.to_owned()).or_default();
        with(own);
        own.touch();
        // (Under the lock, so that the newest is what stays. It is a few names.)
        store::put(LINKS, &state.links);
    }
    env::spawn(share());
    true
}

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

/// Brings this TV and the account to the same, both ways.
pub async fn share() {
    // One after the other: the second then sees what the first has changed.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    if state().who.is_none() {
        return;
    }
    let Some((account, key)) = profiles::main_account() else { return };
    let there = match profiles::library_entry(&key, SHARED).await {
        Ok(entry) => entry,
        Err(why) => return tracing::info!(%why, "the account doesn't say who the friends are"),
    };
    let there: BTreeMap<String, Links> = there.and_then(|name| serde_json::from_str(&name).ok()).unwrap_or_default();
    // (Signed in as somebody else meanwhile? Then it's none of their business.)
    if profiles::main_account().is_none_or(|(now, _)| now != account) {
        return;
    }
    let (ours, new) = {
        let mut state = state();
        if state.who.is_none() {
            return;
        }
        let new = merge(&mut state.links, &there);
        if new {
            store::put(LINKS, &state.links);
        }
        // Only who is on this account: this TV may know others.
        let ours: BTreeMap<String, Links> =
            state.links.iter().filter(|(who, links)| account.contains(*who) && links.at > 0).map(|(who, links)| (who.clone(), links.clone())).collect();
        (ours, new)
    };
    if new {
        came();
        look(false);
    }
    let mut all = there.clone();
    if merge(&mut all, &ours)
        && let Some(entry) = entry(&all)
        && let Err(why) = profiles::save_library_entry(&key, &entry).await
    {
        return tracing::info!(%why, "the account couldn't be told who the friends are");
    }
    tracing::info!(profiles = all.len(), new, "who is who is the same everywhere");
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

/// Looks a name up, and takes it if there is such a member.
fn check(place: Place, name: String, take: impl FnOnce(String) + Send + 'static) {
    CHECKING.fetch_add(1, Ordering::SeqCst);
    came();
    env::spawn(async move {
        let answer = member(place, &name).await;
        CHECKING.fetch_sub(1, Ordering::SeqCst);
        match answer {
            Ok(()) => take(name),
            Err(words) => said(Err(words)),
        }
        came();
    });
}

/// Something of one's own was changed: it's on the screen, and perhaps there is somebody new to ask.
fn changed(who: &str, ask: bool, with: impl FnOnce(&mut Links)) {
    if change(who, with) {
        said(Ok(()));
        came();
        if ask {
            look(true);
        }
    }
}

/// Who the open profile is there. Nothing: it's taken away again.
pub fn be(place: Place, typed: &str) {
    let Some(who) = state().who.clone() else { return };
    let set = move |name: String| {
        changed(&who, true, |links| if place == Place::Trakt { links.trakt = name } else { links.letterboxd = name });
    };
    if typed.trim().is_empty() {
        return set(String::new());
    }
    let name = ratings::tidy_name(typed);
    if name.is_empty() {
        return said(Err("That isn’t a valid username.".to_owned()));
    }
    check(place, name, set);
}

/// Somebody on Letterboxd.
pub fn follow(typed: &str) {
    let Some(who) = state().who.clone() else { return };
    let name = ratings::tidy_name(typed);
    if name.is_empty() {
        return said(Err("That isn’t a valid Letterboxd username.".to_owned()));
    }
    if own().follows.contains(&name) {
        return said(Err("Already added.".to_owned()));
    }
    check(Place::Letterboxd, name, move |name| {
        changed(&who, true, |links| {
            if !links.follows.contains(&name) {
                links.follows.push(name);
            }
        });
    });
}

pub fn unfollow(name: &str) {
    let Some(who) = state().who.clone() else { return };
    if change(&who, |links| links.follows.retain(|other| other != name)) {
        came();
        look(true);
    }
}

/// Whether the row is on Home.
pub fn show(on: bool) {
    let Some(who) = state().who.clone() else { return };
    if change(&who, |links| links.away = !on) {
        came();
    }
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
        // (Word for word what the PC app writes.)
        assert_eq!(back.name, r#"{"a":{"trakt":"","letterboxd":"anna","follows":[],"away":false,"at":5}}"#);
    }

    fn rated(imdb: &str, stars: f32, said: &str, days: i64) -> Rated {
        let when = Utc::now() - chrono::Duration::days(days);
        Rated { imdb: imdb.to_owned(), kind: "movie".to_owned(), title: imdb.to_uppercase(), stars, said: said.to_owned(), when, ..Rated::default() }
    }

    fn person(name: &str, rated: Vec<Rated>) -> Person {
        Person { id: name.to_owned(), name: name.to_owned(), picture: String::new(), rated }
    }

    #[test]
    fn stars_from_one_site_and_words_from_the_other() {
        let people = [
            person("ann", vec![rated("tt1", 3.0, "", 1), rated("tt1", 0.0, "Long.", 5)]),
            person("bo", vec![rated("tt1", 5.0, "", 2)]),
            person("cy", vec![rated("tt2", 5.0, "", 2)]),
        ];
        let said = said_of(&people, "tt1");
        assert_eq!(said.iter().map(|one| (one.name.as_str(), one.stars, one.said.as_str())).collect::<Vec<_>>(), [("bo", 5.0, ""), ("ann", 3.0, "Long.")]);
        assert!(said_of(&people, "").is_empty());
        let many: Vec<Person> = (0..20).map(|i| person(&i.to_string(), vec![rated("tt1", 4.0, "", 1)])).collect();
        assert_eq!(said_of(&many, "tt1").len(), MOST_SAID);
    }

    #[test]
    fn whoever_is_on_both_sites_is_one_friend() {
        let on = |id: &str, stars: f32, said: &str| Person { id: id.to_owned(), ..person("Jonas", vec![rated("tt1", stars, said, 1)]) };
        let people = [on("trakt:jonas-b", 4.5, ""), on("letterboxd:jonasb", 0.0, "Slow."), on("trakt:freja", 4.0, "")];
        let said = said_of(&people, "tt1");
        assert_eq!(said.iter().map(|one| (one.stars, one.said.as_str())).collect::<Vec<_>>(), [(4.5, "Slow."), (4.0, "")]);
        let heard = Heard { people: vec![on("trakt:jonas-b", 4.5, ""), on("letterboxd:jonasb", 4.5, "Slow.")], ..Heard::default() };
        assert_eq!(picked(&heard, &HashSet::new(), Utc::now(), 10)[0].more, 0);
    }

    #[test]
    fn the_row_leaves_out_what_was_seen() {
        let heard = Heard {
            people: vec![person("ann", vec![rated("tt1", 4.0, "", 1), rated("tt2", 5.0, "", 1), rated("tt3", 5.0, "", 1)]), person("bo", vec![rated("tt1", 5.0, "", 1)])],
            own: vec![rated("tt2", 2.0, "", 1)],
            ..Heard::default()
        };
        let row = picked(&heard, &HashSet::from(["tt3".to_owned()]), Utc::now(), 10);
        assert_eq!(row.len(), 1);
        assert_eq!((row[0].imdb.as_str(), row[0].title.as_str(), row[0].name.as_str(), row[0].stars, row[0].more), ("tt1", "TT1", "bo", 5.0, 1));
    }

    #[test]
    fn a_profile_is_opened_changed_and_closed() {
        env::install_for_tests();
        let mine = Links { follows: vec!["someone".into()], at: 5, ..Links::default() };
        let all = BTreeMap::from([("me".to_owned(), mine.clone())]);
        store::put(LINKS, &all);
        let people = vec![person("ann", vec![rated("tt1", 4.0, "Good.", 1)])];
        // Fresh: nobody is asked.
        store::put("friends:me", &Heard { at: Some(Utc::now()), people, linked: all, form: FORM, ..Heard::default() });
        opened("me");
        assert_eq!(own(), mine);
        assert!(!busy());
        assert_eq!((liked(&HashSet::new(), 5).len(), about("tt1").len()), (1, 1));
        show(false);
        assert!(own().away && own().at > 5);
        assert!(liked(&HashSet::new(), 5).is_empty());
        assert_eq!(about("tt1").len(), 1);
        unfollow("someone");
        assert!(own().follows.is_empty() && about("tt1").is_empty());
        assert!(store::get::<BTreeMap<String, Links>>(LINKS)["me"].follows.is_empty());
        closed();
        assert_eq!(own(), Links::default());
        show(true);
        assert!(store::get::<BTreeMap<String, Links>>(LINKS)["me"].away);
    }
}
