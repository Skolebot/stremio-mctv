//! How the matches stand that are on now. The scores are SportScore's (sportscore.com), which is free for open programs
//! that say where the numbers are from: the Sports page has the link. Only asked while that page is looked at, and
//! never about whom: the answer is a list of everything that is being played.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use chrono::{DateTime, Timelike, Utc};
use serde::Deserialize;

/// Their answers are a minute old at most, so more often would only bring the same.
const EVERY: Duration = Duration::from_secs(45);

#[derive(Clone, Debug, Deserialize)]
struct Game {
    home: String,
    away: String,
    #[serde(default, deserialize_with = "number")]
    home_score: Option<u16>,
    #[serde(default, deserialize_with = "number")]
    away_score: Option<u16>,
    #[serde(default)]
    status_text: String,
    time: DateTime<Utc>,
}

/// (They come as words, numbers or nothing.)
fn number<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<u16>, D::Error> {
    Ok(match Option::<serde_json::Value>::deserialize(from)? {
        Some(serde_json::Value::Number(number)) => number.as_u64().and_then(|number| number.try_into().ok()),
        Some(serde_json::Value::String(word)) => word.trim().parse().ok(),
        _ => None,
    })
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    matches: Vec<serde_json::Value>,
}

/// How it stands, in the order the guide names the two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    pub a: u16,
    pub b: u16,
    /// Which part of the match it is.
    pub part: String,
    pub basketball: bool,
}

/// A match in the guide that is on.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub a: String,
    pub b: String,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub basketball: bool,
}

impl Wanted {
    fn key(&self) -> (String, String, DateTime<Utc>) {
        (self.a.clone(), self.b.clone(), self.from)
    }
}

#[derive(Default)]
struct Known {
    scores: HashMap<(String, String, DateTime<Utc>), Score>,
    asked: Option<Instant>,
}

fn known() -> MutexGuard<'static, Known> {
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn of(a: &str, b: &str, from: DateTime<Utc>) -> Option<Score> {
    known().scores.get(&(a.to_owned(), b.to_owned(), from)).cloned()
}

/// Asks how these stand, unless that was only just done. Tells whether anything is new.
pub async fn ask(wanted: Vec<Wanted>) -> bool {
    {
        let mut known = known();
        if wanted.is_empty() || known.asked.is_some_and(|asked| asked.elapsed() < EVERY) {
            return false;
        }
        known.asked = Some(Instant::now());
        known.scores.retain(|(_, _, from), _| *from > Utc::now() - chrono::Duration::hours(12));
    }
    let mut news = false;
    for basketball in [false, true] {
        let these: Vec<&Wanted> = wanted.iter().filter(|wanted| wanted.basketball == basketball).collect();
        if these.is_empty() {
            continue;
        }
        let games = playing(if basketball { "basketball" } else { "football" }).await;
        let mut known = known();
        for one in these {
            // (One that is over isn't in the list any more: it stays as it was last.)
            if let Some(score) = games.iter().find_map(|game| stands(game, one)) {
                news |= known.scores.insert(one.key(), score.clone()) != Some(score);
            }
        }
    }
    news
}

async fn playing(sport: &str) -> Vec<Game> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(15)).build().unwrap_or_default());
    let mut site = std::borrow::Cow::Borrowed("https://sportscore.com");
    // (For trying the app out on a computer: invented matches.)
    #[cfg(debug_assertions)]
    if let Ok(lab) = std::env::var("FRIENDS_LAB") {
        site = format!("{lab}/scores").into();
    }
    let now = Utc::now();
    // (What began before midnight belongs to the day before.)
    let days = std::iter::once(now).chain((now.hour() < 4).then(|| now - chrono::Duration::days(1)));
    let mut all = Vec::new();
    for day in days {
        let link = format!("{site}/api/v1/fixtures/?sport={sport}&status=live&limit=200&date={}&src=stremio-tv", day.format("%Y-%m-%d"));
        let asked = async { client.get(link).send().await?.error_for_status()?.json::<Answer>().await };
        match asked.await {
            Ok(answer) => all.extend(answer.matches.into_iter().filter_map(|game| serde_json::from_value(game).ok())),
            Err(error) => tracing::debug!(error = %error.without_url(), "no scores"),
        }
    }
    tracing::info!(sport, games = all.len(), "live scores");
    all
}

fn stands(game: &Game, one: &Wanted) -> Option<Score> {
    let (home, away) = (game.home_score?, game.away_score?);
    if game.time < one.from - chrono::Duration::minutes(30) || game.time >= one.to {
        return None;
    }
    let score = |a, b| Some(Score { a, b, part: game.status_text.clone(), basketball: one.basketball });
    if same(&game.home, &one.a) && same(&game.away, &one.b) {
        score(home, away)
    } else if same(&game.home, &one.b) && same(&game.away, &one.a) {
        // (American guides name the guests first.)
        score(away, home)
    } else {
        None
    }
}

/// The words of a team's name that say who it is.
fn words(name: &str) -> Vec<String> {
    const ALSO: [(&str, &str); 27] = [
        ("kobenhavn", "copenhagen"), ("munchen", "munich"), ("koln", "cologne"), ("agf", "aarhus"), ("arhus", "aarhus"), ("aab", "aalborg"), ("ob", "odense"), ("man", "manchester"), ("utd", "united"),
        ("psg", "paris"), ("spurs", "tottenham"), ("wolves", "wolverhampton"), ("danmark", "denmark"), ("sverige", "sweden"), ("norge", "norway"), ("tyskland", "germany"), ("frankrig", "france"),
        ("spanien", "spain"), ("italien", "italy"), ("holland", "netherlands"), ("belgien", "belgium"), ("ostrig", "austria"), ("schweiz", "switzerland"), ("polen", "poland"), ("kroatien", "croatia"),
        ("skotland", "scotland"), ("kvinder", "women"),
    ];
    let plain: String = name
        .chars()
        .flat_map(char::to_lowercase)
        .map(|letter| match letter {
            'à'..='æ' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ø' => 'o',
            'ù'..='ü' => 'u',
            letter if letter.is_alphanumeric() => letter,
            _ => ' ',
        })
        .collect();
    plain
        .split_whitespace()
        .filter(|word| !["fc", "if", "bk", "ac", "as", "cf", "sc", "sv", "fk", "ik", "afc", "ssc", "tsg", "vfb", "vfl", "rb", "1", "04", "05", "07", "de", "club"].contains(word))
        .map(|word| ALSO.iter().find(|(from, _)| *from == word).map_or(word, |(_, to)| to).to_owned())
        .collect()
}

/// Whether both names are the same team's: one says all that the other does, and neither is a team for others.
fn same(one: &str, other: &str) -> bool {
    let (one, other) = (words(one), words(other));
    let (short, long) = if one.len() <= other.len() { (&one, &other) } else { (&other, &one) };
    let second = |word: &String| ["women", "w", "ii", "2", "b", "reserves", "u17", "u18", "u19", "u20", "u21", "u23"].contains(&word.as_str());
    !short.is_empty() && short.iter().all(|word| long.contains(word)) && one.iter().any(second) == other.iter().any(second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_are_known_by_other_names() {
        for (one, other) in [("FC København", "FC Copenhagen"), ("Bayern München", "Bayern Munich"), ("Lakers", "Los Angeles Lakers"), ("Man Utd", "Manchester United"), ("Brøndby IF", "Brondby"), ("Danmark", "Denmark"), ("PSG", "Paris Saint-Germain")] {
            assert!(same(one, other), "{one} {other}");
        }
        for (one, other) in [("Manchester City", "Manchester United"), ("Arsenal", "Arsenal Women"), ("Denmark", "Denmark U21"), ("Hobro", "Hobro IK 2"), ("FC", "IF")] {
            assert!(!same(one, other), "{one} {other}");
        }
    }

    #[test]
    fn a_score_is_told_in_the_guides_order() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        let game: Game = serde_json::from_str(r#"{"home":"Boston Celtics","away":"Los Angeles Lakers","home_score":"101","away_score":98,"status":"live","status_text":"4th quarter","live_minute":null,"time":"2026-12-29T01:00:00+00:00"}"#).unwrap();
        let mut one = Wanted { a: "Lakers".into(), b: "Celtics".into(), from: at("2026-12-29T00:45:00Z"), to: at("2026-12-29T04:00:00Z"), basketball: true };
        assert_eq!(stands(&game, &one), Some(Score { a: 98, b: 101, part: "4th quarter".into(), basketball: true }));
        one.from = at("2026-12-29T03:00:00Z");
        assert_eq!(stands(&game, &one), None);
        let early: Game = serde_json::from_str(r#"{"home":"A","away":"B","home_score":null,"away_score":"","time":"2026-12-29T01:00:00+00:00"}"#).unwrap();
        assert_eq!((early.home_score, early.away_score), (None, None));
    }
}
