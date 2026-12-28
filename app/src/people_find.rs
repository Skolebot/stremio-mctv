//! Who somebody is that is known from films: Wikipedia's open search says it and has a picture. And something from the
//! library when nobody can decide. (Shared with the television's app: nothing of a window in here.)

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use serde::Deserialize;
use stremio_core::types::library::LibraryItem;

const MOST: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub note: String,
    pub picture: String,
}

static FOUND: LazyLock<Mutex<HashMap<String, Vec<Person>>>> = LazyLock::new(Mutex::default);

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    pages: Vec<PageOf>,
}

#[derive(Deserialize)]
struct PageOf {
    title: String,
    description: Option<String>,
    thumbnail: Option<Thumbnail>,
}

#[derive(Deserialize)]
struct Thumbnail {
    url: String,
}

/// Who among the pages is known from films, in a few words.
fn people(answer: Answer) -> Vec<Person> {
    const WORK: [&str; 9] = ["actor", "actress", "film director", "filmmaker", "comedian", "screenwriter", "television presenter", "film producer", "film composer"];
    answer
        .pages
        .into_iter()
        .filter_map(|page| {
            let about = page.description?;
            let small = about.to_lowercase();
            // (Not "list of films by the actor", nor a character.)
            let somebody = WORK.iter().any(|work| small.contains(work))
                && !["list of", "wikimedia", "character", "film by", "series", "album", "award", "surname"].iter().any(|not| small.contains(not))
                && !page.title.to_lowercase().contains("filmography");
            somebody.then(|| Person {
                // "Chris Evans (actor)"
                name: page.title.split(" (").next().unwrap_or_default().to_owned(),
                note: about.split(" (").next().unwrap_or_default().to_owned(),
                picture: page
                    .thumbnail
                    .map(|picture| if picture.url.starts_with("//") { format!("https:{}", picture.url) } else { picture.url })
                    .unwrap_or_default(),
            })
        })
        .take(MOST)
        .collect()
}

pub async fn find(query: &str) -> Vec<Person> {
    let key = query.to_lowercase();
    if let Some(found) = FOUND.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return found.clone();
    }
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            // (Wikipedia asks for a name and where it comes from.)
            .user_agent("StremioTV/1.5 (https://github.com/Skolebot/stremio-mctv)")
            .build()
            .unwrap_or_default()
    });
    let mut site = std::borrow::Cow::Borrowed("https://en.wikipedia.org");
    // (For trying the app out on a computer: invented people instead of the real ones.)
    #[cfg(debug_assertions)]
    if let Ok(lab) = std::env::var("FRIENDS_LAB") {
        site = format!("{lab}/wiki").into();
    }
    let Ok(url) = url::Url::parse_with_params(&format!("{site}/w/rest.php/v1/search/title"), [("q", query), ("limit", "8")]) else {
        return Vec::new();
    };
    let asked = async { CLIENT.get(url).send().await?.error_for_status()?.json::<Answer>().await };
    match asked.await {
        Ok(answer) => {
            let found = people(answer);
            let mut known = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
            if known.len() > 300 {
                known.clear();
            }
            known.insert(key, found.clone());
            found
        }
        Err(error) => {
            tracing::debug!(error = %error.without_url(), "Wikipedia didn't answer");
            Vec::new()
        }
    }
}

/// Something from the library: not yet seen if there is any, and not the same as last time.
pub fn any<'a>(items: impl Iterator<Item = &'a LibraryItem>, last: &str, chance: u64) -> Option<&'a LibraryItem> {
    let all: Vec<&LibraryItem> = items.filter(|item| !item.removed && !item.temp).collect();
    let new: Vec<&LibraryItem> = all.iter().copied().filter(|item| item.state.times_watched == 0 && item.state.flagged_watched == 0).collect();
    let mut choice = if new.is_empty() { all } else { new };
    if choice.len() > 1 {
        choice.retain(|item| item.id != last);
    }
    // (The library has no order of its own: the same number must mean the same title.)
    choice.sort_by(|a, b| a.id.cmp(&b.id));
    let index = usize::try_from(chance % choice.len().max(1) as u64).unwrap_or_default();
    choice.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_from_films() {
        let answer: Answer = serde_json::from_str(
            r#"{"pages":[
            {"title":"Tom Hanks","description":"American actor (born 1956)","thumbnail":{"url":"//upload.wikimedia.org/a/60px-x.jpg"}},
            {"title":"Tom Hanks filmography","description":"List of films by the actor","thumbnail":null},
            {"title":"Chris Evans (actor)","description":"American actor (born 1981)"},
            {"title":"Tom","description":"Given name"},{"title":"Tom Hardy","description":null}]}"#,
        )
        .unwrap();
        let found = people(answer);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].name.as_str(), found[0].note.as_str()), ("Tom Hanks", "American actor"));
        assert_eq!(found[0].picture, "https://upload.wikimedia.org/a/60px-x.jpg");
        assert_eq!(found[1].name, "Chris Evans");
    }
}
