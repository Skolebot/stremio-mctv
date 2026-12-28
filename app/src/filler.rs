//! Which episodes of an anime are filler or a recap: a small mark beside them, nothing more.
//!
//! animefillerlist.com knows it. It counts episodes from the first to the last, Stremio by season,
//! so they are matched by the day they first aired.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use slint::Model;

use crate::{EpisodeItem, MainWindow};

/// A show that is still running has new episodes; what was said of old ones stays.
const KEPT_DAYS: i64 = 6;
const SITE: &str = "https://www.animefillerlist.com";
const MOST_PARTS: usize = 3;
/// Between two pages, so as not to be a burden.
const PAUSE: Duration = Duration::from_millis(1_200);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Filler,
    /// Partly from the manga.
    Mixed,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Filler => "Filler",
            Self::Mixed => "Part Filler",
        }
    }
}

/// A day, and what aired on it.
type Days = HashMap<NaiveDate, Vec<Aired>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Aired {
    number: u32,
    title: String,
    kind: Option<Kind>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    at: i64,
    days: Days,
}

/// By show, then by episode.
static KNOWN: LazyLock<Mutex<HashMap<String, HashMap<String, Kind>>>> = LazyLock::new(Mutex::default);

fn known() -> MutexGuard<'static, HashMap<String, HashMap<String, Kind>>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The word for the mark beside this episode; empty for nearly all.
pub fn mark(show: &str, episode: &str) -> &'static str {
    known().get(show).and_then(|show| show.get(episode)).map_or("", |kind| kind.word())
}

/// An episode as Stremio has it.
pub struct Episode {
    pub id: String,
    pub title: String,
    pub released: Option<DateTime<Utc>>,
}

/// Finds out for a show that was opened, and puts the marks where its episodes are shown.
pub fn look_up(ui: slint::Weak<MainWindow>, show: String, name: String, episodes: Vec<Episode>) {
    if episodes.is_empty() || known().contains_key(&show) || !crate::config::load_config().mark_fillers {
        return;
    }
    tokio::spawn(async move {
        let place = format!("fillers:{show}");
        let kept = crate::db::get_setting(&place).await.ok().flatten().and_then(|text| serde_json::from_str::<Kept>(&text).ok());
        let days = match kept {
            Some(kept) if Utc::now().timestamp() - kept.at < KEPT_DAYS * 86_400 => kept.days,
            old => match ask(&name).await {
                Ok(days) => {
                    let kept = Kept { at: Utc::now().timestamp(), days };
                    if let Ok(text) = serde_json::to_string(&kept) {
                        let _ = crate::db::set_setting(&place, &text).await;
                    }
                    kept.days
                }
                Err(error) => {
                    tracing::info!(%error, "could not find out which episodes are filler");
                    match old {
                        Some(old) => old.days,
                        None => return,
                    }
                }
            },
        };
        let marks = match_up(&days, &episodes);
        tracing::info!(episodes = episodes.len(), marked = marks.len(), "filler episodes are known");
        known().insert(show.clone(), marks);
        let _ = ui.upgrade_in_event_loop(move |ui| {
            for list in [ui.get_detail_episodes(), ui.get_player_episodes()] {
                put(&show, &list);
            }
        });
    });
}

fn put(show: &str, list: &slint::ModelRc<EpisodeItem>) {
    for row in 0..list.row_count() {
        let Some(mut episode) = list.row_data(row) else { continue };
        let mark = mark(show, &episode.id);
        if !mark.is_empty() && episode.mark != mark {
            episode.mark = mark.into();
            list.set_row_data(row, episode);
        }
    }
}

/// The day it aired in Japan can be the one before or after; with more than one that day, the
/// title decides.
fn match_up(days: &Days, episodes: &[Episode]) -> HashMap<String, Kind> {
    let plain = |title: &str| title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let mut marks = HashMap::new();
    for episode in episodes {
        let Some(day) = episode.released.map(|time| time.date_naive()) else { continue };
        let near: Vec<&Aired> = [0, -1, 1]
            .into_iter()
            .filter_map(|off| days.get(&(day + chrono::Duration::days(off))))
            .flatten()
            .collect();
        let title = plain(&episode.title);
        let one = near
            .iter()
            .find(|aired| !title.is_empty() && plain(&aired.title) == title)
            .or_else(|| near.first().filter(|_| near.iter().all(|aired| aired.kind == near[0].kind)));
        if let Some(kind) = one.and_then(|aired| aired.kind) {
            marks.insert(episode.id.clone(), kind);
        }
    }
    marks
}

/// A page of the list's.
async fn page(client: &reqwest::Client, what: &str) -> anyhow::Result<String> {
    Ok(client.get(format!("{SITE}{what}")).send().await?.error_for_status()?.text().await?)
}

/// What is said about a show, on one page or a few.
async fn ask(name: &str) -> anyhow::Result<Days> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent("Stremio-TV").build()?;
    let mut days = Days::new();
    for (i, link) in parts_of(&shows(&client).await?, name).into_iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        for (day, aired) in episodes_in(&page(&client, &link).await?) {
            days.entry(day).or_default().push(aired);
        }
    }
    Ok(days)
}

/// Every show there is: its page and its name. (Asked for now and then only.)
async fn shows(client: &reqwest::Client) -> anyhow::Result<Vec<(String, String)>> {
    #[derive(Serialize, Deserialize)]
    struct All {
        at: i64,
        shows: Vec<(String, String)>,
    }
    const PLACE: &str = "filler-shows";
    let kept = crate::db::get_setting(PLACE).await.ok().flatten().and_then(|text| serde_json::from_str::<All>(&text).ok());
    if let Some(kept) = kept.filter(|kept| Utc::now().timestamp() - kept.at < 2 * KEPT_DAYS * 86_400) {
        return Ok(kept.shows);
    }
    let shows = shows_in(&page(client, "/shows").await?);
    anyhow::ensure!(!shows.is_empty(), "the list of shows can't be read");
    if let Ok(text) = serde_json::to_string(&All { at: Utc::now().timestamp(), shows: shows.clone() }) {
        let _ = crate::db::set_setting(PLACE, &text).await;
    }
    Ok(shows)
}

/// What stands between two marks, and what comes after.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<(&'a str, &'a str)> {
    let rest = &text[text.find(from)? + from.len()..];
    let end = rest.find(to)?;
    Some((&rest[..end], &rest[end..]))
}

fn words(html: &str) -> String {
    html.replace("&#039;", "'").replace("&#39;", "'").replace("&quot;", "\"").replace("&amp;", "&").trim().to_owned()
}

fn shows_in(mut html: &str) -> Vec<(String, String)> {
    let mut shows = Vec::new();
    while let Some((link, rest)) = between(html, "href=\"/shows/", "\"") {
        html = rest;
        if let Some((name, _)) = between(rest, ">", "<").filter(|(name, _)| !link.contains('/') && !name.trim().is_empty()) {
            shows.push((format!("/shows/{link}"), words(name)));
        }
    }
    shows
}

fn episodes_in(html: &str) -> Vec<(NaiveDate, Aired)> {
    html.split("<tr ")
        .filter_map(|row| {
            let number = between(row, "class=\"Number\">", "<")?.0.trim().parse().ok()?;
            let (kind, _) = between(between(row, "class=\"Type\"", "</td>")?.0, "<span>", "<")?;
            let day = NaiveDate::parse_from_str(between(row, "class=\"Date\">", "<")?.0.trim(), "%Y-%m-%d").ok()?;
            let title = between(row, "class=\"Title\">", "</td>").and_then(|(cell, _)| between(cell, ">", "<")).map(|(title, _)| words(title)).unwrap_or_default();
            let kind = match kind.to_lowercase() {
                kind if kind.contains("mixed") => Some(Kind::Mixed),
                kind if kind.contains("filler") => Some(Kind::Filler),
                _ => None,
            };
            Some((day, Aired { number, title, kind }))
        })
        .collect()
}

/// A name without what people write differently.
fn plain_name(name: &str) -> String {
    let name: String = name.replace('×', "x").chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    name.replace("uu", "u").replace("ou", "o")
}

/// The pages about a show. Stremio's one can be several there: "Bleach" goes on as
/// "Bleach: Thousand-Year Blood War".
fn parts_of(shows: &[(String, String)], name: &str) -> Vec<String> {
    let wanted = plain_name(match plain_name(name).as_str() {
        "caseclosed" => "Detective Conan",
        _ => name,
    });
    if wanted.is_empty() {
        return Vec::new();
    }
    let not = ["Films", "OVA", "OAD", "Special", "Movie", "Definitive", "Manga Canon"];
    let mut found: Vec<(bool, &String)> = shows
        .iter()
        .filter(|(_, listed)| !not.iter().any(|not| listed.contains(not)))
        .filter_map(|(link, listed)| {
            // "Attack on Titan (Shingeki no Kyojin)", "Hunter × Hunter (2011)"
            let (first, second) = listed.split_once('(').map_or((listed.as_str(), ""), |(first, second)| (first, second.trim_end().trim_end_matches(')')));
            let same = [first, second, listed].into_iter().any(|one| plain_name(one) == wanted);
            let after = first.split_once(':').is_some_and(|(before, _)| plain_name(before) == wanted);
            (same || after).then_some((!same, link))
        })
        .collect();
    found.sort();
    found.into_iter().take(MOST_PARTS).map(|(_, link)| link.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_are_matched_by_day_and_title() {
        let text = r#"<tbody>
 <tr class="manga_canon odd" id="eps-1"><td class="Number">1</td><td class="Title"><a href="/shows/naruto/enter" rel="nofollow">Enter</a></td><td class="Type"><span>Manga Canon</span></td><td class="Date">2002-10-03</td> </tr>
 <tr class="filler even" id="eps-26"><td class="Number">26</td><td class="Title"><a href="/shows/naruto/special" rel="nofollow">Special Report!</a></td><td class="Type"><span>Filler</span></td><td class="Date">2003-04-02</td> </tr>
 <tr class="filler odd" id="eps-101"><td class="Number">101</td><td class="Title"><a href="/shows/naruto/gotta" rel="nofollow">Gotta See! Kakashi&#039;s Face</a></td><td class="Type"><span>Mixed Canon/Filler</span></td><td class="Date">2004-09-15</td> </tr>
 <tr class="manga_canon even" id="eps-102"><td class="Number">102</td><td class="Title"><a href="/shows/naruto/mission" rel="nofollow">Mission</a></td><td class="Type"><span>Manga Canon</span></td><td class="Date">2004-09-15</td> </tr>
 <tr class="filler even" id="eps-103"><td class="Number">103</td><td class="Title"><a href="x">No day</a></td><td class="Type"><span>Filler</span></td><td class="Date"></td> </tr></tbody>"#;
        let mut days = Days::new();
        for (day, one) in episodes_in(text) {
            days.entry(day).or_default().push(one);
        }
        assert_eq!(days.len(), 3);
        let episode = |id: &str, title: &str, day: &str| Episode {
            id: id.to_owned(),
            title: title.to_owned(),
            released: Some(format!("{day}T10:00:00Z").parse().unwrap()),
        };
        let marks = match_up(
            &days,
            &[
                episode("a", "Enter", "2002-10-03"),
                episode("b", "Another name", "2003-04-01"),
                episode("c", "gotta see kakashis face", "2004-09-15"),
                episode("d", "Mission", "2004-09-15"),
                // Two that day, and it's neither by name: better no mark than a wrong one.
                episode("e", "Something else", "2004-09-16"),
                episode("f", "Enter", "2010-01-01"),
            ],
        );
        assert_eq!(marks.len(), 2);
        assert_eq!((marks["b"], marks["c"]), (Kind::Filler, Kind::Mixed));
    }
    #[test]
    fn a_show_is_found_by_its_names() {
        let html = r#"<li><a href="/shows/attack-titan">Attack on Titan (Shingeki no Kyojin)</a></li><li><a href="/shows/hunter-x-hunter">Hunter × Hunter (2011)</a></li>
            <a href="/shows/hunter-x-hunter-1999">Hunter × Hunter </a><a href="/shows/bleach">BLEACH</a><a href="/shows/bleach-films">Bleach Films</a>
            <a href="/shows/bleach-thousand-year-blood-war">Bleach: Thousand-Year Blood War (Bleach: Sennen Kessen-hen)</a><a href="/shows/haikyuu">Haikyu!!</a>
            <a href="/shows/detective-conan">Detective Conan</a><a href="/shows/dr-stone">Dr. STONE</a><a href="/shows/naruto/x">An episode</a>"#;
        let shows = shows_in(html);
        assert_eq!(shows.len(), 9);
        let find = |name: &str| parts_of(&shows, name).join(" ");
        assert_eq!(find("Attack on Titan"), "/shows/attack-titan");
        assert_eq!(find("Shingeki no Kyojin"), "/shows/attack-titan");
        assert_eq!(find("Hunter x Hunter"), "/shows/hunter-x-hunter /shows/hunter-x-hunter-1999");
        assert_eq!(find("Bleach"), "/shows/bleach /shows/bleach-thousand-year-blood-war");
        assert_eq!(find("Haikyuu!!"), "/shows/haikyuu");
        assert_eq!(find("Case Closed"), "/shows/detective-conan");
        assert_eq!(find("Dr. Stone"), "/shows/dr-stone");
        assert_eq!(find("Something else"), "");
    }
}
