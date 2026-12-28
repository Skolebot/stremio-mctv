//! What a person's friends gave the films they saw, on Trakt and Letterboxd, for a row on Home.
//!
//! Trakt has an API for it. Letterboxd only has each member's public feed, which names films by
//! their TMDB number; Cinemeta is asked for the IMDb id by title and year.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};

use chrono::{DateTime, NaiveDate, Utc};
use futures::StreamExt;
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

const TRAKT: &str = "https://api.trakt.tv";
const LETTERBOXD: &str = "https://letterboxd.com";
const CINEMETA: &str = "https://v3-cinemeta.strem.io";

/// Where a site is. (For trying the app out on a computer: invented members instead of the real ones.)
pub fn at(site: &'static str) -> std::borrow::Cow<'static, str> {
    #[cfg(debug_assertions)]
    if let Ok(lab) = std::env::var("FRIENDS_LAB") {
        let what = [(TRAKT, "trakt"), (LETTERBOXD, "lbx")].iter().find(|(one, _)| *one == site).map_or("cine", |(_, what)| what);
        return format!("{lab}/{what}").into();
    }
    site.into()
}

/// How long to leave a site alone when it says "too often" and not for how long.
const BUSY_FOR: Duration = Duration::from_secs(60);
/// In one call, so that a first visit doesn't take for ever. The rest follow next time.
const MOST_LOOK_UPS: usize = 60;
const AT_ONCE: usize = 4;
/// Friends must have liked it, on the whole.
const GOOD_ENOUGH: f32 = 3.5;
/// The middle of the scale: more than this speaks for a title, less against it.
const SO_SO: f32 = 2.5;
const HALF_AS_NEW_DAYS: f32 = 120.0;
/// An old rating still says something.
const LEAST_WEIGHT: f32 = 0.25;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rated {
    pub imdb: String,
    /// "movie" or "series".
    pub kind: String,
    pub title: String,
    pub year: i32,
    /// 0.5 to 5, or nought: only written about.
    pub stars: f32,
    pub when: DateTime<Utc>,
    /// What they wrote, where that is, and whether it gives something away.
    pub said: String,
    pub link: String,
    pub spoils: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    /// "trakt:slug" or "letterboxd:name".
    pub id: String,
    pub name: String,
    /// An https link, or empty.
    pub picture: String,
    pub rated: Vec<Rated>,
}

impl Person {
    /// Whoever has the same name on both sites is one person.
    pub fn who(&self) -> String {
        match self.id.split_once(':') {
            Some((site, name)) if site != "profile" => name.to_lowercase().replace(['-', '_'], ""),
            _ => self.id.clone(),
        }
    }
}

/// Everybody once, with everything they are here as.
pub fn each_once(people: &[Person]) -> Vec<Vec<&Person>> {
    let mut all: Vec<(String, Vec<&Person>)> = Vec::new();
    for person in people {
        let who = person.who();
        match all.iter_mut().find(|(other, _)| *other == who) {
            Some((_, same)) => same.push(person),
            None => all.push((who, vec![person])),
        }
    }
    all.into_iter().map(|(_, same)| same).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// There is no such member.
    Unknown,
    /// Private.
    Hidden,
    Busy(Duration),
    /// Anything else, in a few words and without links.
    Off(String),
}

/// A title to suggest, and who liked it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub imdb: String,
    pub kind: String,
    pub title: String,
    /// Index into the people, and their stars; best first.
    pub from: Vec<(usize, f32)>,
}

pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Stremio-TV/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The bare name out of whatever was typed or pasted; empty if it can't be one.
pub fn tidy_name(typed: &str) -> String {
    let typed = typed.trim().to_lowercase();
    let link = typed.strip_prefix("https://").or_else(|| typed.strip_prefix("http://")).unwrap_or(&typed);
    let link = link.strip_prefix("www.").unwrap_or(link);
    let link = link.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = link.split('/').filter(|part| !part.is_empty()).collect();
    let name = match parts.as_slice() {
        ["letterboxd.com", name, ..] | ["trakt.tv" | "app.trakt.tv", "users" | "profile", name, ..] => name,
        [name] if !["letterboxd.com", "trakt.tv", "app.trakt.tv"].contains(name) => name,
        _ => return String::new(),
    };
    let name = name.strip_prefix('@').unwrap_or(name).trim();
    let fits = name.len() <= 64
        && name.chars().any(|c| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if fits { name.to_owned() } else { String::new() }
}

/// Everything that isn't plainly safe in a link, written as %XX.
pub fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// A name as one step of a link. "." and ".." would lead somewhere else.
fn step(user: &str) -> Result<String, Trouble> {
    if matches!(user, "" | "." | "..") {
        return Err(Trouble::Unknown);
    }
    Ok(encoded(user))
}

/// What a status other than success means. `retry_after` is in seconds.
fn trouble(site: &str, status: StatusCode, retry_after: Option<&str>) -> Trouble {
    match status.as_u16() {
        404 => Trouble::Unknown,
        // Trakt asks for a sign-in to see a private profile; 423 is a locked account.
        401 | 423 => Trouble::Hidden,
        429 => Trouble::Busy(retry_after.and_then(|seconds| seconds.trim().parse().ok()).map_or(BUSY_FOR, Duration::from_secs)),
        code => Trouble::Off(format!("{site} answered {code}")),
    }
}

/// The text of a page, or what stood in the way. The error itself is not passed on: it has the
/// link in it, and the link has the name.
async fn fetch(site: &str, request: reqwest::RequestBuilder) -> Result<String, Trouble> {
    let lost = |error: reqwest::Error| {
        tracing::info!(timed_out = error.is_timeout(), "{site} couldn't be reached");
        Trouble::Off(format!("{site} couldn't be reached"))
    };
    let answer = request.send().await.map_err(lost)?;
    let status = answer.status();
    if !status.is_success() {
        tracing::info!(status = status.as_u16(), "{site} didn't give it");
        let retry_after = answer.headers().get(header::RETRY_AFTER).and_then(|value| value.to_str().ok());
        return Err(trouble(site, status, retry_after));
    }
    answer.text().await.map_err(lost)
}

// Trakt

#[derive(Deserialize)]
struct Profile {
    username: String,
    name: Option<String>,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    deleted: bool,
    ids: Option<ProfileIds>,
    images: Option<Images>,
}

#[derive(Deserialize)]
struct ProfileIds {
    slug: Option<String>,
}

#[derive(Deserialize)]
struct Images {
    avatar: Option<Avatar>,
}

#[derive(Deserialize)]
struct Avatar {
    full: Option<String>,
}

#[derive(Deserialize)]
struct Followed {
    user: Profile,
}

#[derive(Deserialize)]
struct RatedItem {
    rated_at: DateTime<Utc>,
    rating: u8,
    movie: Option<Media>,
    show: Option<Media>,
}

#[derive(Deserialize)]
struct Media {
    title: String,
    year: Option<i32>,
    ids: MediaIds,
}

#[derive(Deserialize)]
struct MediaIds {
    imdb: Option<String>,
}

fn read<T: DeserializeOwned>(text: &str) -> Result<T, Trouble> {
    serde_json::from_str(text).map_err(|_| Trouble::Off("Trakt's answer can't be read".to_owned()))
}

/// Trakt's picture links may come without "https://".
fn secure_link(link: &str) -> String {
    let bare = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")).unwrap_or(link);
    let bare = bare.trim_start_matches('/');
    if bare.is_empty() { String::new() } else { format!("https://{bare}") }
}

fn person_of(profile: Profile) -> Result<Person, Trouble> {
    if profile.deleted {
        return Err(Trouble::Unknown);
    }
    if profile.private {
        return Err(Trouble::Hidden);
    }
    let slug = profile.ids.and_then(|ids| ids.slug).filter(|slug| !slug.is_empty()).unwrap_or_else(|| profile.username.to_lowercase());
    Ok(Person {
        id: format!("trakt:{slug}"),
        name: profile.name.filter(|name| !name.trim().is_empty()).unwrap_or(profile.username),
        picture: profile.images.and_then(|images| images.avatar).and_then(|avatar| avatar.full).map(|link| secure_link(&link)).unwrap_or_default(),
        rated: Vec::new(),
    })
}

/// Those who are private or gone are left out.
fn people_followed(text: &str) -> Result<Vec<Person>, Trouble> {
    Ok(read::<Vec<Followed>>(text)?.into_iter().filter_map(|followed| person_of(followed.user).ok()).collect())
}

fn rated_in(text: &str) -> Result<Vec<Rated>, Trouble> {
    Ok(read::<Vec<RatedItem>>(text)?
        .into_iter()
        .filter_map(|item| {
            let (kind, media) = match (item.movie, item.show) {
                (Some(movie), _) => ("movie", movie),
                (None, Some(show)) => ("series", show),
                (None, None) => return None,
            };
            Some(Rated {
                imdb: media.ids.imdb.filter(|imdb| imdb.starts_with("tt"))?,
                kind: kind.to_owned(),
                title: media.title,
                year: media.year.unwrap_or_default(),
                stars: (1..=10).contains(&item.rating).then(|| f32::from(item.rating) / 2.0)?,
                when: item.rated_at,
                ..Rated::default()
            })
        })
        .collect())
}

async fn trakt(client: &reqwest::Client, key: &str, path: &str) -> Result<String, Trouble> {
    let request = client
        .get(format!("{}{path}", at(TRAKT)))
        .header(header::CONTENT_TYPE, "application/json")
        .header("trakt-api-version", "2")
        .header("trakt-api-key", key);
    fetch("Trakt", request).await
}

/// Name and picture.
pub async fn trakt_profile(client: &reqwest::Client, key: &str, user: &str) -> Result<Person, Trouble> {
    let text = trakt(client, key, &format!("/users/{}?extended=full,images", step(user)?)).await?;
    person_of(read(&text)?)
}

/// Whom they follow.
pub async fn trakt_following(client: &reqwest::Client, key: &str, user: &str) -> Result<Vec<Person>, Trouble> {
    let text = trakt(client, key, &format!("/users/{}/following?extended=full,images", step(user)?)).await?;
    let people = people_followed(&text)?;
    tracing::info!(people = people.len(), "Trakt said who is followed");
    Ok(people)
}

/// The latest films and shows they rated, newest first. (Trakt gives twenty-five of each to whoever isn't signed in.)
pub async fn trakt_ratings(client: &reqwest::Client, key: &str, user: &str) -> Result<Vec<Rated>, Trouble> {
    let user = step(user)?;
    let page = |what: &str| format!("/users/{user}/ratings/{what}?page=1&limit=100");
    let (movies, shows) = (page("movies"), page("shows"));
    let (movies, shows) = tokio::try_join!(trakt(client, key, &movies), trakt(client, key, &shows))?;
    let mut rated = rated_in(&movies)?;
    rated.extend(rated_in(&shows)?);
    rated.sort_by_key(|one| std::cmp::Reverse(one.when));
    tracing::info!(titles = rated.len(), "Trakt gave ratings");
    Ok(rated)
}

// Letterboxd

/// A film in somebody's diary, not yet with an IMDb id.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    tmdb: String,
    title: String,
    year: i32,
    stars: f32,
    when: DateTime<Utc>,
    said: String,
    link: String,
    spoils: bool,
}

/// CDATA sections written as ordinary escaped text, so that nothing in a review looks like a tag.
fn without_cdata(mut xml: &str) -> String {
    let mut plain = String::with_capacity(xml.len());
    while let Some((before, rest)) = xml.split_once("<![CDATA[") {
        let (inside, after) = rest.split_once("]]>").unwrap_or((rest, ""));
        plain.push_str(before);
        plain.push_str(&inside.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        xml = after;
    }
    plain.push_str(xml);
    plain
}

fn character(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = entity.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)
        }
    }
}

/// One pass, so that "&amp;lt;" stays "&lt;".
fn unescaped(text: &str) -> String {
    let mut parts = text.split('&');
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match part.split_once(';').and_then(|(entity, rest)| Some((character(entity)?, rest))) {
            Some((one, rest)) => {
                plain.push(one);
                plain.push_str(rest);
            }
            None => {
                plain.push('&');
                plain.push_str(part);
            }
        }
    }
    plain
}

/// What stands in the first such tag.
fn tag(xml: &str, name: &str) -> Option<String> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    let (inside, _) = rest.split_once(&format!("</{name}>"))?;
    Some(unescaped(inside.trim()))
}

/// Longer than this is read where it was written.
const MOST_SAID: usize = 1500;
const SPOILS: &str = "This review may contain spoilers.";

/// The words of a review, without its tags; each paragraph on a line of its own.
fn words_of(html: &str) -> String {
    let html = html.replace(['\n', '\r'], " ");
    let mut parts = html.split('<');
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (tag, rest) = part.split_once('>').unwrap_or((part, ""));
        let tag = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or_default().to_ascii_lowercase();
        if matches!(tag.as_str(), "p" | "br" | "blockquote" | "li" | "div") {
            text.push('\n');
        }
        text.push_str(rest);
    }
    let lines = text.lines().map(|line| unescaped(&line.split_whitespace().collect::<Vec<_>>().join(" ")));
    lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Not longer than so many letters, and never in the middle of a word.
fn shortened(text: String, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else { return text };
    let cut = &text[..end];
    let cut = cut.rfind(char::is_whitespace).map_or(cut, |space| &cut[..space]);
    format!("{}…", cut.trim_end_matches([' ', ',', '.', '\n']))
}

/// What was written about a film, and whether it gives something away. (A film only watched says so in the same place.)
fn review(item: &str) -> (String, bool) {
    let Some(html) = tag(item, "description").filter(|_| item.contains("letterboxd-review-")) else { return Default::default() };
    let words = words_of(&html);
    let spoils = words.starts_with(SPOILS);
    let words = words.strip_prefix(SPOILS).unwrap_or(&words).trim().to_owned();
    (shortened(words, MOST_SAID), spoils)
}

/// Only Letterboxd's own pages are ever opened.
fn its_page(link: String) -> String {
    if ["https://letterboxd.com/", "https://boxd.it/"].iter().any(|site| link.starts_with(site)) { link } else { String::new() }
}

/// Lists, and films with neither stars nor words, give nothing.
fn entry(item: &str) -> Option<Entry> {
    let (said, spoils) = review(item);
    let stars: f32 = tag(item, "letterboxd:memberRating").and_then(|stars| stars.parse().ok()).unwrap_or(0.0);
    if stars == 0.0 && said.is_empty() {
        return None;
    }
    let day = NaiveDate::parse_from_str(&tag(item, "letterboxd:watchedDate")?, "%Y-%m-%d").ok()?;
    Some(Entry {
        tmdb: tag(item, "tmdb:movieId").filter(|id| !id.is_empty())?,
        title: tag(item, "letterboxd:filmTitle")?,
        year: tag(item, "letterboxd:filmYear").and_then(|year| year.parse().ok()).unwrap_or_default(),
        stars: (stars == 0.0 || (0.5..=5.0).contains(&stars)).then_some(stars)?,
        // Only the day is known.
        when: day.and_hms_opt(12, 0, 0)?.and_utc(),
        link: if said.is_empty() { String::new() } else { its_page(tag(item, "link").unwrap_or_default()) },
        said,
        spoils,
    })
}

/// The member's shown name and their films, newest first, each once. None if it isn't a feed.
fn feed(xml: &str) -> Option<(String, Vec<Entry>)> {
    let xml = without_cdata(xml);
    let (_, channel) = xml.split_once("<channel>")?;
    let mut items = channel.split("<item>");
    let title = tag(items.next()?, "title")?;
    let name = title.strip_prefix("Letterboxd - ").unwrap_or(&title).to_owned();
    let mut entries: Vec<Entry> = items.filter_map(|item| entry(item.split("</item>").next()?)).collect();
    entries.sort_by_key(|one| std::cmp::Reverse(one.when));
    // Seen again: the latest word counts, but what was written earlier is still what they wrote.
    let mut once: Vec<Entry> = Vec::with_capacity(entries.len());
    for one in entries {
        match once.iter_mut().find(|had| had.tmdb == one.tmdb) {
            Some(had) => {
                if had.said.is_empty() {
                    (had.said, had.link, had.spoils) = (one.said, one.link, one.spoils);
                }
                if had.stars == 0.0 {
                    had.stars = one.stars;
                }
            }
            None => once.push(one),
        }
    }
    Some((name, once))
}

async fn member_feed(client: &reqwest::Client, user: &str) -> Result<(String, Vec<Entry>), Trouble> {
    let xml = fetch("Letterboxd", client.get(format!("{}/{}/rss/", at(LETTERBOXD), step(user)?))).await?;
    feed(&xml).ok_or_else(|| Trouble::Off("Letterboxd's feed can't be read".to_owned()))
}

/// The shown name of a member, to see that there is one.
pub async fn letterboxd_member(client: &reqwest::Client, user: &str) -> Result<String, Trouble> {
    Ok(member_feed(client, user).await?.0)
}

// Cinemeta

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    metas: Vec<Meta>,
}

#[derive(Deserialize)]
struct Meta {
    id: Option<String>,
    imdb_id: Option<String>,
    name: Option<String>,
    #[serde(rename = "releaseInfo")]
    release_info: Option<String>,
}

fn without_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ť' | 'ţ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        _ => c,
    }
}

/// A title without what two sites write differently.
fn plain_title(title: &str) -> String {
    let small = title.to_lowercase().replace('&', " and ");
    let small = small.trim();
    let small = ["the ", "a ", "an "].iter().find_map(|article| small.strip_prefix(article)).unwrap_or(small);
    // (Accents written as a mark of their own are not letters, and drop out here.)
    small.chars().filter(|c| c.is_alphanumeric()).map(without_accent).collect()
}

/// The IMDb id of the film with this name and nearly this year; the exact year wins.
fn same_film(catalog: Catalog, title: &str, year: i32) -> Option<String> {
    let wanted = plain_title(title);
    if wanted.is_empty() || year == 0 {
        return None;
    }
    catalog
        .metas
        .into_iter()
        .filter_map(|meta| {
            if plain_title(&meta.name?) != wanted {
                return None;
            }
            // "1999", or "1999–2003"
            let released: i32 = meta.release_info?.get(..4)?.parse().ok()?;
            let off = released.abs_diff(year);
            let imdb = [meta.imdb_id, meta.id].into_iter().flatten().find(|id| id.starts_with("tt"))?;
            (off <= 1).then_some((off, imdb))
        })
        .min_by_key(|(off, _)| *off)
        .map(|(_, imdb)| imdb)
}

/// Empty when Cinemeta has no such film; an error when it didn't say.
async fn imdb_of(client: reqwest::Client, title: String, year: i32) -> Result<String, Trouble> {
    let link = format!("{}/catalog/movie/top/search={}.json", at(CINEMETA), encoded(&title));
    let text = fetch("Cinemeta", client.get(link)).await?;
    let catalog = serde_json::from_str(&text).map_err(|_| Trouble::Off("Cinemeta's answer can't be read".to_owned()))?;
    Ok(same_film(catalog, &title, year).unwrap_or_default())
}

/// The films to ask about now.
fn not_yet_known(entries: &[Entry], known: &HashMap<String, String>) -> Vec<Entry> {
    entries.iter().filter(|one| !known.contains_key(&one.tmdb)).take(MOST_LOOK_UPS).cloned().collect()
}

/// Those with an IMDb id.
fn rated_films(entries: Vec<Entry>, known: &HashMap<String, String>) -> Vec<Rated> {
    entries
        .into_iter()
        .filter_map(|one| {
            let imdb = known.get(&one.tmdb).filter(|imdb| !imdb.is_empty())?.clone();
            Some(Rated { imdb, kind: "movie".to_owned(), title: one.title, year: one.year, stars: one.stars, when: one.when, said: one.said, link: one.link, spoils: one.spoils })
        })
        .collect()
}

/// A member and what their diary says. `known` goes from TMDB to IMDb id and is filled as it
/// goes; empty there means looked for and not found.
pub async fn letterboxd(client: &reqwest::Client, user: &str, known: &mut HashMap<String, String>) -> Result<Person, Trouble> {
    let (name, entries) = member_feed(client, user).await?;

    let ask: Vec<_> = not_yet_known(&entries, known)
        .into_iter()
        .map(|one| {
            let client = client.clone();
            async move { (one.tmdb, imdb_of(client, one.title, one.year).await) }
        })
        .collect();
    let asked = ask.len();
    let mut answers = futures::stream::iter(ask).buffer_unordered(AT_ONCE);
    let mut failed = 0;
    while let Some((tmdb, answer)) = answers.next().await {
        match answer {
            Ok(imdb) => {
                known.insert(tmdb, imdb);
            }
            // Not kept, so that it's asked again.
            Err(_) => failed += 1,
        }
    }

    let films = entries.len();
    let rated = rated_films(entries, known);
    tracing::info!(films, asked, failed, found = rated.len(), "a Letterboxd feed is read");
    Ok(Person { id: format!("letterboxd:{user}"), name, picture: String::new(), rated })
}

// What to suggest

/// How much a rating still counts. A day in the future is today.
fn weight(when: DateTime<Utc>, now: DateTime<Utc>) -> f32 {
    let days = (now - when).num_seconds().max(0) as f32 / 86_400.0;
    0.5_f32.powf(days / HALF_AS_NEW_DAYS).max(LEAST_WEIGHT)
}

/// The titles friends liked that haven't been seen, the most spoken for first.
pub fn picks(people: &[Person], seen: &HashSet<String>, now: DateTime<Utc>, most: usize) -> Vec<Pick> {
    // By title, then by person: their newest word on it.
    let mut titles: BTreeMap<&str, BTreeMap<String, (usize, &Rated)>> = BTreeMap::new();
    for (index, person) in people.iter().enumerate() {
        let who = person.who();
        for rated in &person.rated {
            if rated.imdb.is_empty() || seen.contains(&rated.imdb) || !(0.5..=5.0).contains(&rated.stars) {
                continue;
            }
            let one = titles.entry(&rated.imdb).or_default().entry(who.clone()).or_insert((index, rated));
            if rated.when > one.1.when {
                *one = (index, rated);
            }
        }
    }
    let mut ranked: Vec<(f32, DateTime<Utc>, Pick)> = titles
        .into_iter()
        .filter_map(|(imdb, by_person)| {
            let mut ratings: Vec<(usize, &Rated)> = by_person.into_values().collect();
            let average = ratings.iter().map(|(_, rated)| rated.stars).sum::<f32>() / ratings.len() as f32;
            if average < GOOD_ENOUGH {
                return None;
            }
            ratings.sort_by(|a, b| b.1.stars.total_cmp(&a.1.stars).then(b.1.when.cmp(&a.1.when)).then(a.0.cmp(&b.0)));
            let score = ratings.iter().map(|(_, rated)| (rated.stars - SO_SO) * weight(rated.when, now)).sum::<f32>();
            let newest = ratings.iter().map(|(_, rated)| rated).max_by_key(|rated| rated.when)?;
            let pick = Pick {
                imdb: imdb.to_owned(),
                kind: newest.kind.clone(),
                title: newest.title.clone(),
                from: ratings.iter().map(|(index, rated)| (*index, rated.stars)).collect(),
            };
            Some((score, newest.when.min(now), pick))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    ranked.into_iter().take(most).map(|(_, _, pick)| pick).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    #[test]
    fn a_name_is_taken_from_what_people_paste() {
        for typed in [
            "anna",
            "  Anna  ",
            "@anna",
            "https://letterboxd.com/anna/",
            "http://www.letterboxd.com/Anna/films/diary/",
            "letterboxd.com/anna?utm=1",
            "https://trakt.tv/users/anna",
            "trakt.tv/users/anna/ratings",
            "app.trakt.tv/profile/anna",
            "https://app.trakt.tv/users/anna#top",
        ] {
            assert_eq!(tidy_name(typed), "anna", "{typed}");
        }
        assert_eq!(tidy_name("sean-r_2"), "sean-r_2");
        for typed in ["", "   ", "@", "..", "anna smith", "anna@example.com", "letterboxd.com", "https://trakt.tv/", "trakt.tv/movies/x", "https://example.com/anna", "bjørn"] {
            assert_eq!(tidy_name(typed), "", "{typed}");
        }
    }

    #[test]
    fn a_trakt_profile_is_read() {
        let text = r#"{"username":"Sean","private":false,"deleted":false,"name":"Sean R","vip":true,
            "ids":{"slug":"sean","trakt":1},"images":{"avatar":{"full":"walter.trakt.tv/a/x.jpg"}}}"#;
        let person = person_of(read(text).unwrap()).unwrap();
        assert_eq!((person.id.as_str(), person.name.as_str()), ("trakt:sean", "Sean R"));
        assert_eq!(person.picture, "https://walter.trakt.tv/a/x.jpg");
        assert_eq!(secure_link("https://a.example/x.png"), "https://a.example/x.png");
        assert_eq!(secure_link("http://a.example/x.png"), "https://a.example/x.png");
        assert_eq!(secure_link(""), "");
    }

    #[test]
    fn private_and_gone_users_are_left_out() {
        let text = r#"[
            {"followed_at":"2024-01-01T00:00:00.000Z","user":{"username":"open","private":false,"deleted":false,"name":null,"ids":{"slug":"open","trakt":1}}},
            {"followed_at":"2024-01-01T00:00:00.000Z","user":{"username":"shut","private":true,"deleted":false,"ids":{"slug":"shut","trakt":2}}},
            {"followed_at":"2024-01-01T00:00:00.000Z","user":{"username":"gone","private":false,"deleted":true,"ids":{"slug":null,"trakt":3}}}]"#;
        let people = people_followed(text).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!((people[0].name.as_str(), people[0].picture.as_str()), ("open", ""));
        assert!(matches!(people_followed("<html>"), Err(Trouble::Off(_))));
    }

    #[test]
    fn trakt_ratings_are_read() {
        let text = r#"[
            {"rated_at":"2025-03-02T10:00:00.000Z","rating":9,"type":"movie","movie":{"title":"Heat","year":1995,"ids":{"trakt":1,"slug":"heat","imdb":"tt0113277","tmdb":949}}},
            {"rated_at":"2025-03-01T10:00:00.000Z","rating":1,"type":"show","show":{"title":"Dark","year":null,"ids":{"trakt":2,"slug":"dark","imdb":"tt5753856"}}},
            {"rated_at":"2025-03-01T10:00:00.000Z","rating":8,"type":"movie","movie":{"title":"No id","year":2000,"ids":{"trakt":3,"slug":"x","imdb":null}}}]"#;
        let rated = rated_in(text).unwrap();
        assert_eq!(rated.len(), 2);
        assert_eq!((rated[0].imdb.as_str(), rated[0].kind.as_str(), rated[0].stars, rated[0].year), ("tt0113277", "movie", 4.5, 1995));
        assert_eq!((rated[1].kind.as_str(), rated[1].stars, rated[1].year), ("series", 0.5, 0));
    }

    #[test]
    fn statuses_say_what_is_wrong() {
        let of = |code: u16, after| trouble("Trakt", StatusCode::from_u16(code).unwrap(), after);
        assert_eq!(of(404, None), Trouble::Unknown);
        assert_eq!(of(401, None), Trouble::Hidden);
        assert_eq!(of(423, None), Trouble::Hidden);
        assert_eq!(of(429, Some("10")), Trouble::Busy(Duration::from_secs(10)));
        assert_eq!(of(429, None), Trouble::Busy(BUSY_FOR));
        assert_eq!(of(403, None), Trouble::Off("Trakt answered 403".to_owned()));
    }

    const FEED: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:letterboxd="https://letterboxd.com" xmlns:tmdb="https://themoviedb.org">
 <channel>
  <title>Letterboxd - Anna &amp; Co</title>
  <link>https://letterboxd.com/anna/</link>
  <item> <title>Am&#233;lie, 2001 - ★★★★½</title> <letterboxd:watchedDate>2026-11-02</letterboxd:watchedDate> <letterboxd:rewatch>No</letterboxd:rewatch>
   <letterboxd:filmTitle>Am&#xE9;lie</letterboxd:filmTitle> <letterboxd:filmYear>2001</letterboxd:filmYear> <letterboxd:memberRating>4.5</letterboxd:memberRating>
   <tmdb:movieId>194</tmdb:movieId> <description><![CDATA[ <p><img src="x.jpg"/></p> <letterboxd:memberRating>0.5</letterboxd:memberRating> </item> ]]></description> </item>
  <item> <title>No stars</title> <letterboxd:watchedDate>2026-12-01</letterboxd:watchedDate>
   <letterboxd:filmTitle>Unrated</letterboxd:filmTitle> <letterboxd:filmYear>2010</letterboxd:filmYear> <tmdb:movieId>1</tmdb:movieId> </item>
  <item> <title>A list</title> <guid isPermaLink="false">letterboxd-list-1</guid> <description><![CDATA[<ul><li>Heat</li></ul>]]></description> </item>
  <item> <letterboxd:watchedDate>2026-12-20</letterboxd:watchedDate> <letterboxd:filmTitle><![CDATA[Fast & Furious]]></letterboxd:filmTitle>
   <letterboxd:filmYear>2009</letterboxd:filmYear> <letterboxd:memberRating>3.0</letterboxd:memberRating> <tmdb:movieId>13804</tmdb:movieId> </item>
  <item> <letterboxd:watchedDate>2025-01-01</letterboxd:watchedDate> <letterboxd:filmTitle>Am&#xE9;lie</letterboxd:filmTitle>
   <letterboxd:filmYear>2001</letterboxd:filmYear> <letterboxd:memberRating>2.0</letterboxd:memberRating> <tmdb:movieId>194</tmdb:movieId> </item>
 </channel>
</rss>"#;

    #[test]
    fn a_feed_gives_rated_films_newest_first() {
        let (name, entries) = feed(FEED).unwrap();
        assert_eq!(name, "Anna & Co");
        let found: Vec<_> = entries.iter().map(|one| (one.tmdb.as_str(), one.title.as_str(), one.year, one.stars)).collect();
        assert_eq!(found, [("13804", "Fast & Furious", 2009, 3.0), ("194", "Amélie", 2001, 4.5)]);
        assert_eq!(entries[1].when, time("2026-11-02T12:00:00Z"));
        assert!(feed("<html><title>Nope</title></html>").is_none());
        assert_eq!(unescaped("&amp;lt; & co &bogus; &#39;"), "&lt; & co &bogus; '");
    }

    #[test]
    fn only_new_films_are_asked_about_and_found_ones_are_kept() {
        let (_, entries) = feed(FEED).unwrap();
        let mut known = HashMap::from([("13804".to_owned(), String::new())]);
        let ask = not_yet_known(&entries, &known);
        assert_eq!(ask.len(), 1);
        assert_eq!(ask[0].tmdb, "194");
        known.insert("194".to_owned(), "tt0211915".to_owned());
        let rated = rated_films(entries.clone(), &known);
        assert_eq!(rated.len(), 1);
        assert_eq!((rated[0].imdb.as_str(), rated[0].kind.as_str()), ("tt0211915", "movie"));
        let many: Vec<Entry> = (0..100).map(|i| Entry { tmdb: i.to_string(), ..entries[0].clone() }).collect();
        assert_eq!(not_yet_known(&many, &HashMap::new()).len(), MOST_LOOK_UPS);
    }

    #[test]
    fn cinemeta_match_needs_the_name_and_nearly_the_year() {
        let find = |title: &str, year| {
            let catalog = serde_json::from_str(
                r#"{"metas":[
                {"id":"tt1","name":"The Matrix","releaseInfo":"2003"},
                {"id":"tt2","name":"The Matrix","releaseInfo":"2000"},
                {"imdb_id":"tt3","id":"kitsu:1","name":"Matrix","releaseInfo":"1999"},
                {"id":"tt4","name":"Amelie","releaseInfo":"2001–2002"},
                {"id":"tt5","name":"Fast and Furious","releaseInfo":"2009"},
                {"id":"tt6","name":"No year"}]}"#,
            )
            .unwrap();
            same_film(catalog, title, year)
        };
        assert_eq!(find("The Matrix", 1999).as_deref(), Some("tt3"));
        assert_eq!(find("matrix!", 2001).as_deref(), Some("tt2"));
        assert_eq!(find("The Matrix", 2010), None);
        assert_eq!(find("Amélie", 2001).as_deref(), Some("tt4"));
        assert_eq!(find("Ame\u{301}lie", 2001).as_deref(), Some("tt4"));
        assert_eq!(find("Fast & Furious", 2009).as_deref(), Some("tt5"));
        assert_eq!(find("The Matrix Reloaded", 2003), None);
        assert_eq!(find("No year", 2000), None);
        assert_eq!(find("Matrix", 0), None);
        assert_eq!(encoded("Fast & Furious?/é"), "Fast%20%26%20Furious%3F%2F%C3%A9");
    }

    fn person(id: &str, rated: &[(&str, f32, &str)]) -> Person {
        Person {
            id: id.to_owned(),
            rated: rated
                .iter()
                .map(|(imdb, stars, day)| Rated {
                    imdb: (*imdb).to_owned(),
                    kind: "movie".to_owned(),
                    title: imdb.to_uppercase(),
                    stars: *stars,
                    when: time(&format!("{day}T12:00:00Z")),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn order(picks: &[Pick]) -> Vec<&str> {
        picks.iter().map(|pick| pick.imdb.as_str()).collect()
    }

    #[test]
    fn several_friends_beat_one_and_new_beats_old() {
        let now = time("2026-12-27T12:00:00Z");
        let people = [
            person("a", &[("one", 5.0, "2026-12-01"), ("many", 4.0, "2026-12-01"), ("old", 5.0, "2020-01-01"), ("meh", 5.0, "2026-12-01")]),
            person("b", &[("many", 4.5, "2026-12-01"), ("meh", 1.0, "2026-12-01")]),
            person("c", &[("many", 4.0, "2026-12-02"), ("newer", 5.0, "2026-12-20")]),
        ];
        let found = picks(&people, &HashSet::new(), now, 10);
        // "meh" averages 3 stars.
        assert_eq!(order(&found), ["many", "newer", "one", "old"]);
        assert_eq!(found[0].from, [(1, 4.5), (2, 4.0), (0, 4.0)]);
        assert_eq!((found[0].title.as_str(), found[0].kind.as_str()), ("MANY", "movie"));
        assert_eq!(order(&picks(&people, &HashSet::new(), now, 2)), ["many", "newer"]);
        let seen = HashSet::from(["many".to_owned()]);
        assert_eq!(order(&picks(&people, &seen, now, 10)), ["newer", "one", "old"]);
    }

    #[test]
    fn a_person_counts_once_with_their_latest_word() {
        let now = time("2026-12-27T12:00:00Z");
        let twice = person("a", &[("x", 5.0, "2026-01-01"), ("x", 2.0, "2026-12-01"), ("y", 2.0, "2026-01-01"), ("y", 4.0, "2026-12-01")]);
        let found = picks(&[twice.clone(), twice], &HashSet::new(), now, 10);
        assert_eq!(order(&found), ["y"]);
        assert_eq!(found[0].from, [(0, 4.0)]);
    }

    #[test]
    fn days_to_come_and_nothing_at_all_are_fine() {
        let now = time("2026-12-27T12:00:00Z");
        assert_eq!(weight(time("2999-01-01T00:00:00Z"), now), 1.0);
        assert_eq!(weight(time("2000-01-01T00:00:00Z"), now), LEAST_WEIGHT);
        assert!((weight(now - chrono::Duration::days(120), now) - 0.5).abs() < 1e-6);
        // A tie goes to the newest.
        let people = [person("a", &[("today", 4.0, "2026-12-27"), ("tomorrow", 4.0, "2027-05-01"), ("lately", 4.0, "2000-01-02"), ("long-ago", 4.0, "2000-01-01")])];
        assert_eq!(order(&picks(&people, &HashSet::new(), now, 10))[2..], ["lately", "long-ago"]);
        assert!(picks(&[], &HashSet::new(), now, 10).is_empty());
        assert!(picks(&[Person::default()], &HashSet::new(), now, 10).is_empty());
        assert!(picks(&people, &HashSet::new(), now, 0).is_empty());
    }

    /// The app runs these on its own threads.
    #[test]
    fn the_calls_can_be_spawned() {
        fn can<T: Send>(_: T) {}
        let client = client().unwrap();
        let mut known = HashMap::new();
        can(trakt_profile(&client, "", "a"));
        can(trakt_following(&client, "", "a"));
        can(trakt_ratings(&client, "", "a"));
        can(letterboxd_member(&client, "a"));
        can(letterboxd(&client, "a", &mut known));
    }

    #[test]
    fn a_review_is_read_with_its_words_and_its_warning() {
        let item = |id: &str, extra: &str, html: &str| {
            format!(
                r#"<title>x</title> <link>https://letterboxd.com/anna/film/heat/</link> <guid isPermaLink="false">letterboxd-{id}-1</guid>
                <letterboxd:watchedDate>2026-12-01</letterboxd:watchedDate> <letterboxd:filmTitle>Heat</letterboxd:filmTitle>
                <letterboxd:filmYear>1995</letterboxd:filmYear> {extra} <tmdb:movieId>949</tmdb:movieId>
                <description><![CDATA[ {html} ]]></description>"#
            )
        };
        let stars = "<letterboxd:memberRating>4.5</letterboxd:memberRating>";
        let read = |item: &str| entry(&without_cdata(item));

        let one = read(&item("review", stars, "<p><img src=\"x.jpg\"/></p> <p>It&#039;s <i>so</i> good &amp; long.</p>\n<p>Twice<br />over.</p>")).unwrap();
        assert_eq!((one.said.as_str(), one.spoils), ("It's so good & long.\nTwice\nover.", false));
        assert_eq!(one.link, "https://letterboxd.com/anna/film/heat/");
        let spoilt = read(&item("review", stars, "<p><img src=\"x.jpg\"/></p> <p><em>This review may contain spoilers.</em></p> <p>He goes back.</p>")).unwrap();
        assert_eq!((spoilt.said.as_str(), spoilt.spoils), ("He goes back.", true));
        // Only watched: that isn't something they wrote.
        let watched = read(&item("watch", stars, "<p><img src=\"x.jpg\"/></p> <p>Watched on Tuesday December 1, 2026.</p>")).unwrap();
        assert_eq!((watched.said.as_str(), watched.link.as_str()), ("", ""));
        // Words without stars count, neither doesn't.
        assert_eq!(read(&item("review", "", "<p>Hm.</p>")).unwrap().stars, 0.0);
        assert!(read(&item("watch", "", "<p>Watched on Tuesday.</p>")).is_none());
        assert_eq!(its_page("https://evil.example/letterboxd.com/".to_owned()), "");
        assert_eq!(shortened("one two, three".to_owned(), 9), "one two…");
        assert_eq!(shortened("øøø".to_owned(), 3), "øøø");
    }
}
