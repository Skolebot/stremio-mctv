//! Which episodes of an anime are filler or a recap: a small mark beside them, nothing more.
//!
//! MyAnimeList knows it, and Jikan hands it out. Its shows are cut up differently from Stremio's
//! (each season is one of its own), so episodes are matched by the day they first aired.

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
/// Seasons, films and specials that share one title.
const MOST_PARTS: usize = 12;
/// A hundred episodes each.
const MOST_PAGES: u32 = 14;
/// Jikan answers three questions a second.
const PAUSE: Duration = Duration::from_millis(380);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Filler,
    Recap,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Filler => "Filler",
            Self::Recap => "Recap",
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
pub fn look_up(ui: slint::Weak<MainWindow>, show: String, episodes: Vec<Episode>) {
    if episodes.is_empty() || known().contains_key(&show) || !crate::config::load_config().mark_fillers {
        return;
    }
    tokio::spawn(async move {
        let place = format!("filler:{show}");
        let kept = crate::db::get_setting(&place).await.ok().flatten().and_then(|text| serde_json::from_str::<Kept>(&text).ok());
        let days = match kept {
            Some(kept) if Utc::now().timestamp() - kept.at < KEPT_DAYS * 86_400 => kept.days,
            old => match ask(&show).await {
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

async fn ask(show: &str) -> anyhow::Result<Days> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(12)).user_agent("Stremio-TV").build()?;
    let parts = parts_of(&client, show).await?;
    let mut days = Days::new();
    for id in parts {
        for page in 1..=MOST_PAGES {
            tokio::time::sleep(PAUSE).await;
            let url = format!("https://api.jikan.moe/v4/anime/{id}/episodes?page={page}");
            let mut answer = client.get(&url).send().await?;
            if answer.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                tokio::time::sleep(Duration::from_secs(2)).await;
                answer = client.get(&url).send().await?;
            }
            // (A film has no list of episodes.)
            if answer.status() == reqwest::StatusCode::NOT_FOUND {
                break;
            }
            let list: Page = answer.error_for_status()?.json().await?;
            for episode in list.data {
                let Some(day) = episode.aired.as_deref().and_then(|day| NaiveDate::parse_from_str(day.get(..10)?, "%Y-%m-%d").ok())
                else {
                    continue;
                };
                let kind = if episode.filler { Some(Kind::Filler) } else { episode.recap.then_some(Kind::Recap) };
                days.entry(day).or_default().push(Aired { number: episode.mal_id, title: episode.title.unwrap_or_default(), kind });
            }
            if !list.pagination.is_some_and(|page| page.has_next_page) {
                break;
            }
        }
    }
    Ok(days)
}

/// MyAnimeList's numbers for a show.
async fn parts_of(client: &reqwest::Client, show: &str) -> anyhow::Result<Vec<u32>> {
    if let Some(id) = show.strip_prefix("mal:") {
        return Ok(id.split(':').next().and_then(|id| id.parse().ok()).into_iter().collect());
    }
    let url = if show.starts_with("tt") {
        format!("https://arm.haglund.dev/api/v2/imdb?id={show}&include=myanimelist")
    } else if let Some(id) = show.strip_prefix("kitsu:") {
        format!("https://arm.haglund.dev/api/v2/ids?source=kitsu&id={id}&include=myanimelist")
    } else {
        anyhow::bail!("not a number MyAnimeList can be found by");
    };
    let said: serde_json::Value = client.get(url).send().await?.error_for_status()?.json().await?;
    let one = |entry: &serde_json::Value| entry["myanimelist"].as_u64().and_then(|id| u32::try_from(id).ok());
    let mut parts: Vec<u32> = match &said {
        serde_json::Value::Array(all) => all.iter().filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    };
    parts.dedup();
    parts.truncate(MOST_PARTS);
    Ok(parts)
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<Listed>,
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
struct Pagination {
    #[serde(default)]
    has_next_page: bool,
}

#[derive(Deserialize)]
struct Listed {
    mal_id: u32,
    title: Option<String>,
    aired: Option<String>,
    #[serde(default)]
    filler: bool,
    #[serde(default)]
    recap: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_are_matched_by_day_and_title() {
        let text = r#"{"pagination":{"last_visible_page":1,"has_next_page":false},"data":[
            {"mal_id":1,"title":"Enter","aired":"2002-10-03T00:00:00+00:00","filler":false,"recap":false},
            {"mal_id":26,"title":"Special Report!","aired":"2003-04-02T00:00:00+00:00","filler":true,"recap":true},
            {"mal_id":101,"title":"Gotta See!","aired":"2004-09-15T00:00:00+00:00","filler":true,"recap":false},
            {"mal_id":102,"title":"Mission","aired":"2004-09-15T00:00:00+00:00","filler":false,"recap":false},
            {"mal_id":103,"title":"No day","aired":null,"filler":true}]}"#;
        let page: Page = serde_json::from_str(text).unwrap();
        assert!(!page.pagination.unwrap().has_next_page);
        let mut days = Days::new();
        for one in page.data {
            let Some(day) = one.aired else { continue };
            let day = NaiveDate::parse_from_str(&day[..10], "%Y-%m-%d").unwrap();
            let kind = if one.filler { Some(Kind::Filler) } else { one.recap.then_some(Kind::Recap) };
            days.entry(day).or_default().push(Aired { number: one.mal_id, title: one.title.unwrap(), kind });
        }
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
                episode("c", "gotta see", "2004-09-15"),
                episode("d", "Mission", "2004-09-15"),
                // Two that day, and it's neither by name: better no mark than a wrong one.
                episode("e", "Something else", "2004-09-16"),
                episode("f", "Enter", "2010-01-01"),
            ],
        );
        assert_eq!(marks.len(), 2);
        assert_eq!((marks["b"], marks["c"]), (Kind::Filler, Kind::Filler));
    }
}
