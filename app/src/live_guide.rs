//! Live TV apart from any window: what add-ons say of channels and their programmes, the list made tidy, and the rows
//! it is shown in. The television's app takes this very file (with `#[path]`), so it asks for nothing of this program.

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::OnceLock,
};
use stremio_core::types::addon::Descriptor;

pub const MOST_CHANNELS: usize = 600;
const MOST_CHIPS: usize = 40;
/// How much of the guide is one day's.
pub const HOURS: i64 = 24;
const SPORT: [&str; 27] = [
    "sport", "football", "fodbold", "soccer", "tennis", "golf", "basket", "hockey", "handball", "håndbold", "boxing", "mma", "ufc", "wrestling",
    "racing", "formula", "motogp", "cycling", "cykling", "nba", "nfl", "nhl", "mlb", "cricket", "rugby", "olympic", "badminton",
];
/// All sports together. (Add-ons name each kind by itself.)
pub const SPORTS: &str = "Sports";
pub const FAVORITES: &str = "Favorites";
pub const MORE: &str = "More";
pub const ALL_CHANNELS: &str = "All Channels";
/// Fewer don't make a row of their own.
const FEW: usize = 3;

/// One catalogue of channels.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    /// The add-on's address without `manifest.json`.
    pub base: String,
    pub kind: String,
    pub id: String,
    pub guide: bool,
    pub pages: bool,
    pub genres: Vec<String>,
    /// It answers only with a genre.
    pub needs_genre: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub logo: String,
    pub genres: Vec<String>,
    pub shows: Vec<Show>,
    /// The country, or whatever group it belongs to; empty if unknown. (`tidy` finds it, and the two below.)
    pub country: String,
    /// "4K", "FHD", "HD", "SD", "RAW", "Backup" or empty.
    pub quality: String,
    /// The picture is its own, not one that many channels share.
    pub own_logo: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    /// Its own number, by which an add-on may have it later.
    pub id: String,
    pub title: String,
    pub text: String,
    pub picture: String,
    pub genres: Vec<String>,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

pub fn is_live(kind: &str) -> bool {
    let kind = kind.to_lowercase();
    kind == "tv" || ["live", "sport", "event", "iptv"].iter().any(|word| kind.contains(word))
}

pub fn sources(addons: &[Descriptor]) -> Vec<Source> {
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

pub fn is_sport<'a>(words: impl IntoIterator<Item = &'a String>) -> bool {
    words.into_iter().any(|word| {
        let word = word.to_lowercase();
        SPORT.iter().any(|sport| word.contains(sport))
    })
}

/// The two that play against each other, if a programme's name says so: `Fodbold: Brøndby IF – FC København (K)`.
pub fn teams(title: &str) -> Option<(String, String)> {
    let title = title.split(['(', '[']).next().unwrap_or_default();
    // (What it is comes before, when and where after.)
    let (first, second) = title.rsplit([':', '|', '•']).find_map(|part| [" – ", " — ", " - ", " vs. ", " vs ", " v ", " mod ", " @ ", " at "].iter().find_map(|between| part.split_once(between)))?;
    let (first, second) = (first.trim(), second.split(',').next().unwrap_or_default().trim());
    let fits = |name: &str| (2..=28).contains(&name.chars().count()) && name.split_whitespace().count() <= 4 && name.chars().any(char::is_alphabetic) && !is_sport([&name.to_owned()]);
    (fits(first) && fits(second) && first != second).then(|| (first.to_owned(), second.to_owned()))
}

/// A team's colour: its own, for the ones that everybody knows, else one that it always has here.
pub fn team_colour(name: &str) -> [u8; 3] {
    const KNOWN: [(&str, [u8; 3]); 74] = [
        ("lakers", [98, 50, 150]), ("celtics", [0, 122, 51]), ("warriors", [29, 80, 165]), ("bulls", [206, 17, 48]), ("miami heat", [152, 0, 46]), ("knicks", [245, 132, 38]), ("76ers", [0, 107, 182]), ("raptors", [190, 17, 55]), ("bucks", [0, 90, 45]), ("cavaliers", [134, 0, 56]),
        ("mavericks", [0, 83, 188]), ("nuggets", [30, 60, 120]), ("suns", [229, 95, 32]), ("clippers", [200, 16, 46]), ("hawks", [225, 58, 52]), ("hornets", [0, 120, 140]), ("orlando magic", [0, 119, 192]), ("pistons", [200, 16, 46]), ("pacers", [240, 175, 30]), ("timberwolves", [40, 90, 140]),
        ("thunder", [0, 125, 195]), ("san antonio", [100, 104, 112]), ("trail blazers", [224, 58, 62]), ("sacramento", [91, 43, 130]), ("grizzlies", [80, 105, 160]), ("pelicans", [20, 60, 110]), ("rockets", [206, 17, 55]), ("brooklyn", [60, 60, 66]),
        ("brøndby", [250, 200, 0]), ("københavn", [32, 74, 160]), ("copenhagen", [32, 74, 160]), ("midtjylland", [40, 40, 46]), ("aarhus", [40, 110, 200]), ("agf", [40, 110, 200]),
        ("nordsjælland", [200, 30, 44]), ("silkeborg", [214, 36, 48]), ("viborg", [22, 128, 74]), ("aab", [206, 26, 50]), ("aalborg", [206, 26, 50]), ("randers", [60, 140, 220]), ("odense", [36, 84, 176]), ("ob", [36, 84, 176]), ("vejle", [200, 24, 40]), ("lyngby", [30, 70, 160]), ("sønderjyske", [90, 170, 226]),
        ("arsenal", [222, 20, 36]), ("liverpool", [200, 16, 46]), ("chelsea", [3, 70, 160]), ("manchester city", [108, 173, 223]), ("manchester united", [218, 32, 32]), ("tottenham", [30, 40, 90]), ("newcastle", [44, 44, 48]), ("everton", [0, 60, 150]), ("aston villa", [120, 20, 60]),
        ("real madrid", [120, 110, 170]), ("barcelona", [165, 0, 68]), ("atlético", [204, 32, 48]), ("bayern", [220, 5, 45]), ("dortmund", [246, 210, 0]), ("juventus", [50, 50, 54]), ("inter", [10, 90, 170]), ("milan", [200, 24, 40]), ("psg", [0, 65, 125]), ("paris", [0, 65, 125]),
        ("danmark", [200, 16, 46]), ("denmark", [200, 16, 46]), ("sverige", [250, 200, 0]), ("sweden", [250, 200, 0]), ("norge", [186, 12, 47]), ("norway", [186, 12, 47]), ("tyskland", [60, 60, 64]), ("germany", [60, 60, 64]), ("england", [30, 60, 130]), ("frankrig", [30, 60, 160]),
    ];
    const OTHERS: [[u8; 3]; 9] = [[31, 111, 235], [11, 143, 106], [122, 92, 255], [255, 122, 26], [232, 93, 158], [215, 38, 61], [0, 150, 170], [245, 183, 0], [104, 84, 200]];
    let name = name.to_lowercase();
    // (A short name has to be a word of its own: `ob` is not in Bobslay.)
    let is = |known: &str| if known.len() > 3 { name.contains(known) } else { name.split_whitespace().any(|word| word == known) };
    KNOWN.iter().find(|(known, _)| is(known)).map_or_else(|| OTHERS[name.bytes().fold(7usize, |all, byte| all.wrapping_mul(31).wrapping_add(byte.into())) % OTHERS.len()], |(_, colour)| *colour)
}

/// The colours of two teams that play each other: the guest's is another one when they are too much alike.
pub fn two_colours(a: &str, b: &str) -> ([u8; 3], [u8; 3]) {
    let (home, guest) = (team_colour(a), team_colour(b));
    let far = |other: [u8; 3]| home.iter().zip(other).map(|(one, other)| (i32::from(*one) - i32::from(other)).pow(2)).sum::<i32>() > 90 * 90;
    let guest = if far(guest) { guest } else { *[[31, 111, 235], [245, 130, 0], [150, 152, 162]].iter().find(|other| far(**other)).unwrap_or(&guest) };
    (home, guest)
}

/// Safe as a part of an address.
pub fn part(text: &str) -> String {
    text.bytes().fold(String::new(), |mut all, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { all.push(byte.into()) } else { all.push_str(&format!("%{byte:02X}")) }
        all
    })
}

pub fn address(source: &Source, extra: &[(&str, String)]) -> String {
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

pub fn channels(answer: &Value, kind: &str) -> Vec<Channel> {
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
                ..Default::default()
            })
        })
        .collect()
}

/// The time the guide shows of a day: today it begins just before now.
pub fn window(day: i64, now: DateTime<Local>) -> (DateTime<Utc>, DateTime<Utc>) {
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
pub fn together(all: Vec<Channel>, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<Channel> {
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

pub async fn ask(source: &Source, genre: &str, day: i64) -> anyhow::Result<Vec<Channel>> {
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

/// The genre to ask for: the chosen one if it has it, else its first if it must have one.
pub fn wanted_genre(source: &Source, chosen: &str) -> String {
    if source.genres.iter().any(|genre| genre == chosen) {
        chosen.to_owned()
    } else if source.needs_genre {
        source.genres.first().cloned().unwrap_or_default()
    } else {
        String::new()
    }
}

/// The genres to choose between: the add-on's, else those that are found in the channels.
pub fn chips(source: Option<&Source>, channels: &[Channel]) -> Vec<String> {
    let mut chips = source.map(|source| source.genres.clone()).unwrap_or_default();
    let here = chips.is_empty();
    if here {
        chips = genres_of(channels);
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
    chips
}

pub fn clock(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn day_name(day: i64) -> String {
    match day {
        0 => "Today".to_owned(),
        -1 => "Yesterday".to_owned(),
        1 => "Tomorrow".to_owned(),
        day => (Local::now().date_naive() + Duration::days(day)).format("%A %-d").to_string(),
    }
}

pub fn remaining(minutes: i64) -> String {
    match minutes {
        ..=0 => "Ending now".to_owned(),
        _ => format!("{} left", crate::how_long::in_words(minutes.unsigned_abs())),
    }
}

pub fn of_genre(channel: &Channel, genre: &str) -> bool {
    if genre == SPORTS {
        return is_sport(&channel.genres) || is_sport([&channel.name]) || channel.shows.iter().any(|show| is_sport(&show.genres));
    }
    channel.genres.iter().any(|one| one == genre) || channel.shows.iter().any(|show| show.genres.iter().any(|one| one == genre))
}

/// The genres that are in it, the most frequent first.
pub fn genres_of(channels: &[Channel]) -> Vec<String> {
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

/// The groups that the channels themselves are in, as their list has them: somebody may have sorted it with care. (Not
/// what their programmes are about.) None if most are in no group.
pub fn groups_of(channels: &[Channel]) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    let mut grouped = 0;
    for channel in channels {
        grouped += usize::from(!channel.genres.is_empty());
        for genre in &channel.genres {
            if !groups.contains(genre) {
                groups.push(genre.clone());
            }
        }
    }
    if grouped * 2 < channels.len() { Vec::new() } else { groups }
}

/// Lines and boxes that lists draw with.
fn is_sign(c: char) -> bool {
    matches!(c, '\u{2190}'..='\u{2bff}' | '\u{1f300}'..='\u{1faff}' | '\u{fe0f}')
}

fn is_strong(c: char) -> bool {
    is_sign(c) || "#=*|~_•»«".contains(c)
}

/// What may stand around a word without being a part of it.
fn is_deco(c: char) -> bool {
    is_strong(c) || c.is_whitespace() || "-–—:+.·<>()[]{}".contains(c)
}

/// The word of a name that only heads a part of the list; empty for a mere line.
fn heading(name: &str) -> Option<String> {
    let name = name.trim();
    if !name.chars().any(char::is_alphanumeric) {
        return Some(String::new());
    }
    let inner = name.trim_matches(is_deco);
    let start = name.len() - name.trim_start_matches(is_deco).len();
    let (before, after) = (&name[..start], &name[start + inner.len()..]);
    let marks = |side: &str| side.chars().filter(|c| !c.is_whitespace() && *c != '\u{fe0f}').count();
    let both = marks(before) >= 2 && marks(after) >= 2;
    // (One on each side, and none within: `|UK| Sky |HD|` is a channel.)
    let one = before.contains(is_strong) && after.contains(is_strong) && !inner.contains(is_strong);
    let mut first = before.chars();
    let line = first.next().is_some_and(|c| (is_strong(c) || c == '-') && first.next() == Some(c) && first.next() == Some(c));
    (both || one || line).then(|| inner.to_owned())
}

/// The codes that such lists put before a name.
const LANDS: &[(&str, &str)] = &[
    ("AD", "Andorra"), ("AE UAE", "United Arab Emirates"), ("AF", "Afghanistan"), ("AFR", "Africa"), ("AL ALB", "Albania"), ("AM", "Armenia"),
    ("AR ARA ARAB", "Arabic"), ("ARG", "Argentina"), ("AT AUT", "Austria"), ("AU AUS", "Australia"), ("AZ", "Azerbaijan"), ("BA", "Bosnia"),
    ("BE BEL", "Belgium"), ("BG BUL", "Bulgaria"), ("BO", "Bolivia"), ("BR BRA", "Brazil"), ("BY", "Belarus"), ("CA CAN", "Canada"), ("CH SUI", "Switzerland"),
    ("CL", "Chile"), ("CN CHN", "China"), ("CO COL", "Colombia"), ("CR", "Costa Rica"), ("CU", "Cuba"), ("CY", "Cyprus"), ("CZ CZE", "Czechia"),
    ("DE GER DEU", "Germany"), ("DK DEN DNK", "Denmark"), ("DO", "Dominican Republic"), ("DZ", "Algeria"), ("EC", "Ecuador"), ("EE", "Estonia"),
    ("EG", "Egypt"), ("ES ESP", "Spain"), ("EXYU EX-YU", "Ex-Yugoslavia"), ("FI FIN", "Finland"), ("FR FRA", "France"), ("GE", "Georgia"),
    ("GR GRE", "Greece"), ("GT", "Guatemala"), ("HK", "Hong Kong"), ("HN", "Honduras"), ("HR CRO", "Croatia"), ("HU HUN", "Hungary"),
    ("ID", "Indonesia"), ("IE IRL", "Ireland"), ("IL ISR", "Israel"), ("IN IND", "India"), ("IR IRN", "Iran"), ("IS ISL", "Iceland"),
    ("IT ITA", "Italy"), ("JP JPN", "Japan"), ("KR KOR", "Korea"), ("KU KURD", "Kurdish"), ("KZ", "Kazakhstan"), ("LAT LATAM", "Latin America"),
    ("LT", "Lithuania"), ("LU", "Luxembourg"), ("LV", "Latvia"), ("MA", "Morocco"), ("MD", "Moldova"), ("MK", "North Macedonia"), ("MT", "Malta"),
    ("MX MEX", "Mexico"), ("MY", "Malaysia"), ("NG", "Nigeria"), ("NI", "Nicaragua"), ("NL NLD", "Netherlands"), ("NO NOR", "Norway"),
    ("NZ", "New Zealand"), ("PA", "Panama"), ("PE", "Peru"), ("PH", "Philippines"), ("PK PAK", "Pakistan"), ("PL POL", "Poland"),
    ("PR", "Puerto Rico"), ("PT POR", "Portugal"), ("PY", "Paraguay"), ("QA", "Qatar"), ("RO ROU", "Romania"), ("RS SRB", "Serbia"),
    ("RU RUS", "Russia"), ("SA KSA", "Saudi Arabia"), ("SE SWE", "Sweden"), ("SI SLO", "Slovenia"), ("SK SVK", "Slovakia"), ("SV", "El Salvador"),
    ("TH", "Thailand"), ("TN", "Tunisia"), ("TR TUR", "Turkey"), ("TW", "Taiwan"), ("UA UKR", "Ukraine"), ("UK GB GBR", "United Kingdom"),
    ("US USA", "United States"), ("UY", "Uruguay"), ("UZ", "Uzbekistan"), ("VE", "Venezuela"), ("VN", "Vietnam"), ("ZA", "South Africa"),
];

/// The country that is meant by a code, or by its name, written in capitals.
fn land(word: &str) -> Option<&'static str> {
    if word.chars().any(char::is_lowercase) {
        return None;
    }
    LANDS.iter().find(|(codes, name)| codes.split(' ').any(|code| code == word) || name.to_uppercase() == word).map(|(_, name)| *name)
}

/// A heading's words as a group's name.
fn group_name(word: &str) -> String {
    let one = |part: &str| {
        if let Some(name) = land(&part.to_uppercase()) {
            return name.to_owned();
        }
        if part.chars().any(char::is_lowercase) {
            return part.to_owned();
        }
        let calm = |word: &str| {
            if word.chars().filter(|c| c.is_alphabetic()).count() < 4 {
                return word.to_owned();
            }
            let mut letters = word.chars();
            letters.next().map(|first| first.to_string() + &letters.as_str().to_lowercase()).unwrap_or_default()
        };
        part.split_whitespace().map(calm).collect::<Vec<_>>().join(" ")
    };
    word.split(is_strong).map(str::trim).filter(|part| !part.is_empty()).map(one).collect::<Vec<_>>().join(" · ")
}

/// The letter that a small raised one, or a small capital, stands for.
fn plain(c: char) -> Option<char> {
    const SMALL: &str = "ᴬᴮᴰᴱᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾᴿᵀᵁⱽᵂᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻ⁰¹²³⁴⁵⁶⁷⁸⁹ᶦᴀʙᴄᴅᴇꜰɢʜɪᴊᴋʟᴍɴᴏᴘʀꜱᴛᴜᴠᴡ";
    const PLAIN: &str = "ABDEGHIJKLMNOPRTUVWABCDEFGHIJKLMNOPRSTUVWXYZ0123456789IABCDEFGHIJKLMNOPRSTUVW";
    SMALL.chars().position(|small| small == c).and_then(|at| PLAIN.chars().nth(at))
}

/// What a word at a name's end says about the picture: a quality, or nothing worth keeping.
fn mark(word: &str, bracketed: bool) -> Option<&'static str> {
    let up = word.to_uppercase();
    let loud = bracketed || word == up;
    Some(match up.as_str() {
        "4K" | "8K" | "UHD" | "2160P" | "3840P" => "4K",
        "FHD" | "1080P" => "FHD",
        "HD" | "720P" => "HD",
        "SD" | "576P" | "480P" if loud => "SD",
        "RAW" if loud => "RAW",
        "BACKUP" | "BKP" => "Backup",
        "HEVC" | "H265" | "H.265" | "H264" | "H.264" | "X265" | "50FPS" | "60FPS" => "",
        "HQ" | "LQ" if loud => "",
        _ => return None,
    })
}

/// Best first.
fn rank(quality: &str) -> u8 {
    ["4K", "FHD", "HD", "RAW", "", "SD", "Backup"].iter().position(|one| *one == quality).map_or(4, |at| at as u8)
}

/// Takes the small raised marks out of a name, wherever they are.
fn lowered(name: &str, marks: &mut Vec<&'static str>) -> String {
    let (mut out, mut run, mut letters) = (String::new(), String::new(), String::new());
    for c in name.chars().map(Some).chain([None]) {
        if let Some((c, letter)) = c.and_then(|c| Some((c, plain(c)?))) {
            run.push(c);
            letters.push(letter);
            continue;
        }
        match mark(&letters, true) {
            Some(found) => {
                marks.push(found);
                out.push(' ');
            }
            None => out.push_str(&run),
        }
        run.clear();
        letters.clear();
        out.extend(c);
    }
    out
}

/// What stands before a name: `IT: `, `US| `, `DK - `, `[UK] `, a flag.
struct Prefix<'a> {
    word: String,
    rest: &'a str,
    /// After a dash only a known code counts: names have dashes too.
    dash: bool,
}

fn prefix(name: &str) -> Option<Prefix<'_>> {
    let apart = |c: char| c.is_whitespace() || ":|-–•·▎│┃❘»◉".contains(c);
    let found = |word: String, rest: &'_ str, dash| {
        let rest = rest.trim_start_matches(apart);
        let word = word.trim().to_owned();
        (!word.is_empty() && word.chars().count() <= 14 && rest.chars().any(char::is_alphanumeric)).then_some((word, rest.len(), dash))
    };
    let mut letters = name.chars();
    let flag = |c: Option<char>| c.filter(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(c)).and_then(|c| char::from_u32(u32::from(c) - 0x1f1e6 + u32::from('A')));
    let found = if let (Some(a), Some(b)) = (flag(letters.next()), flag(letters.next())) {
        found(format!("{a}{b}"), letters.as_str(), false)
    } else if let Some(close) = name.chars().next().and_then(|c| match c {
        '[' => Some(']'),
        '(' => Some(')'),
        '|' => Some('|'),
        _ => None,
    }) {
        name[1..].split_once(close).and_then(|(word, rest)| found(word.to_owned(), rest, false))
    } else {
        let signs = [":", "|", "•", "▎", "│", "┃", "❘", "»", "◉", " - ", " – "];
        let first = signs.iter().filter_map(|sign| name.find(sign).map(|at| (at, *sign))).min_by_key(|(at, _)| *at);
        first.and_then(|(at, sign)| found(name[..at].to_owned(), &name[at + sign.len()..], sign.starts_with(' ')))
    };
    found.map(|(word, length, dash)| Prefix { word, rest: &name[name.len() - length..], dash })
}

/// Takes the marks at the end off.
fn unmarked<'a>(mut name: &'a str, marks: &mut Vec<&'static str>) -> &'a str {
    loop {
        name = trimmed(name);
        let (at, words, bracketed) = match name.chars().last() {
            Some(end @ (')' | ']')) => {
                let Some(at) = name.rfind(if end == ')' { '(' } else { '[' }) else { return name };
                (at, &name[at + 1..name.len() - 1], true)
            }
            Some('|') => {
                let Some(at) = name[..name.len() - 1].rfind('|') else { return name };
                (at, &name[at + 1..name.len() - 1], true)
            }
            _ => {
                let at = name.rfind(|c: char| c.is_whitespace() || c == '|').map_or(0, |at| at + 1);
                (at, &name[at..], false)
            }
        };
        let found: Option<Vec<_>> = words.split_whitespace().map(|word| mark(word, bracketed)).collect();
        // (A name never goes away: `4K` alone is the channel's.)
        match found {
            Some(found) if !found.is_empty() && name[..at].chars().any(char::is_alphanumeric) => marks.extend(found),
            _ => return name,
        }
        name = &name[..at];
    }
}

/// Stray signs at both ends. (`#0` and `Canal+` keep theirs.)
fn trimmed(mut name: &str) -> &str {
    let stray = |c: char| is_sign(c) || "-–—|:•·*#=~_»«".contains(c);
    loop {
        name = name.trim();
        let mut from_end = name.chars().rev();
        let mut from_start = name.chars();
        match (from_end.next(), from_end.next(), from_start.next(), from_start.next()) {
            (Some(end), before, ..) if stray(end) && before.is_none_or(|c| is_sign(end) || ":|".contains(end) || c.is_whitespace() || stray(c)) => {
                name = &name[..name.len() - end.len_utf8()];
            }
            (.., Some(start), after) if stray(start) && after.is_none_or(|c| is_sign(start) || c.is_whitespace() || stray(c)) => {
                name = &name[start.len_utf8()..];
            }
            _ => return name,
        }
    }
}

/// A title's name as it is to be read: a channel's without the country, quality and signs that lists put into it.
pub fn plain_name<'a>(kind: &str, name: &'a str) -> Cow<'a, str> {
    if !is_live(kind) {
        return name.into();
    }
    let channel = Channel { name: name.to_owned(), ..Channel::default() };
    tidy(vec![channel]).pop().map_or(Cow::Borrowed(name), |channel| channel.name.into())
}

/// The list as it is to be shown: headings out of it and naming what follows them, countries and qualities out of
/// the names, and the same channel's qualities side by side, the best first.
pub fn tidy(channels: Vec<Channel>) -> Vec<Channel> {
    // How many begin with the same word: one `CSI: Miami` is a name, twenty `AT&T:` are a group.
    let mut many: HashMap<String, usize> = HashMap::new();
    for channel in &channels {
        if let Some(found) = prefix(channel.name.trim()).filter(|found| !found.dash) {
            *many.entry(found.word).or_default() += 1;
        }
    }
    let mut heading_now = String::new();
    let mut all: Vec<(Channel, bool)> = Vec::new();
    for mut channel in channels {
        if channel.shows.is_empty()
            && let Some(word) = heading(&channel.name)
        {
            if !word.is_empty() {
                heading_now = group_name(&word);
            }
            continue;
        }
        let mut marks = Vec::new();
        let low = lowered(&channel.name, &mut marks).split_whitespace().collect::<Vec<_>>().join(" ");
        let mut name = low.as_str();
        let mut country = None;
        while let Some(found) = prefix(name) {
            let mut words = found.word.split_whitespace();
            let Some(first) = words.next() else { break };
            let more: Option<Vec<_>> = words.map(|word| mark(word, true)).collect();
            if let Some(mut found) = found.word.split_whitespace().map(|word| mark(word, true)).collect::<Option<Vec<_>>>() {
                marks.append(&mut found);
            } else if country.is_some() {
                break;
            } else if let (Some(land), Some(mut more)) = (land(first), more) {
                country = Some(land.to_owned());
                marks.append(&mut more);
            } else if !found.dash && heading_now.is_empty() && many.get(&found.word).is_some_and(|many| *many >= 3) {
                country = Some(found.word.clone());
            } else {
                break;
            }
            name = found.rest;
        }
        let name = unmarked(name, &mut marks);
        let backup = marks.contains(&"Backup");
        if name.chars().any(char::is_alphanumeric) {
            channel.name = name.to_owned();
            if let Some(best) = marks.iter().filter(|one| !one.is_empty()).min_by_key(|one| rank(one)) {
                channel.quality = (*best).to_owned();
            }
        }
        if let Some(country) = country {
            channel.country = country;
        } else if !heading_now.is_empty() {
            channel.country.clone_from(&heading_now);
        }
        all.push((channel, backup));
    }

    // A picture that many different channels have is the add-on's.
    let mut with: HashMap<&str, HashSet<String>> = HashMap::new();
    for (channel, _) in &all {
        with.entry(&channel.logo).or_default().insert(channel.name.to_lowercase());
    }
    let shared: HashSet<String> = with.into_iter().filter(|(_, names)| names.len() > 3).map(|(logo, _)| logo.to_owned()).collect();

    let mut places: HashMap<(String, String), usize> = HashMap::new();
    let mut placed: Vec<(usize, u8, bool, Channel)> = all
        .into_iter()
        .enumerate()
        .map(|(i, (mut channel, backup))| {
            channel.own_logo = !channel.logo.is_empty() && !shared.contains(&channel.logo);
            let place = *places.entry((channel.country.clone(), channel.name.to_lowercase())).or_insert(i);
            (place, rank(&channel.quality), backup, channel)
        })
        .collect();
    placed.sort_by_key(|(place, rank, backup, _)| (*place, *rank, *backup));
    placed.into_iter().map(|(.., channel)| channel).collect()
}

/// One row of the page: its heading and its channels, by their places in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    pub title: String,
    pub channels: Vec<usize>,
}

/// Favourites, then the sports of all countries, then group by group as the list has them.
pub fn shelves(channels: &[Channel], favourite: impl Fn(&str) -> bool) -> Vec<Shelf> {
    let those = |fits: &dyn Fn(&Channel) -> bool| channels.iter().enumerate().filter(|(_, channel)| fits(channel)).map(|(i, _)| i).collect::<Vec<_>>();
    let shelf = |title: &str, channels: Vec<usize>| Shelf { title: title.to_owned(), channels };
    let mut out = Vec::new();
    let loved = those(&|channel| favourite(&channel.id));
    if !loved.is_empty() {
        out.push(shelf(FAVORITES, loved));
    }
    let others = out.len();
    let mut rest;
    if channels.iter().all(|channel| channel.country.is_empty()) {
        let mut genres = groups_of(channels);
        if genres.is_empty() {
            genres = genres_of(channels);
        }
        genres.sort_by_key(|genre| !is_sport([genre]));
        for genre in &genres {
            out.push(shelf(genre, those(&|channel| of_genre(channel, genre))));
        }
        rest = those(&|channel| !genres.iter().any(|genre| of_genre(channel, genre)));
    } else {
        let sports = those(&|channel| of_genre(channel, SPORTS) || is_sport([&channel.country]));
        let sporty = sports.len() >= FEW;
        if sporty {
            out.push(shelf(SPORTS, sports));
        }
        let mut groups: Vec<Shelf> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for (i, channel) in channels.iter().enumerate() {
            let at = *places.entry(&channel.country).or_insert_with(|| {
                groups.push(shelf(&channel.country, Vec::new()));
                groups.len() - 1
            });
            groups[at].channels.push(i);
        }
        rest = Vec::new();
        for group in groups {
            // (A group that is called Sports is in the sports already.)
            if sporty && ["sport", "sports"].contains(&group.title.to_lowercase().as_str()) {
                continue;
            }
            if group.title.is_empty() || group.channels.len() < FEW {
                rest.extend(group.channels);
            } else {
                out.push(group);
            }
        }
        rest.sort_unstable();
    }
    if !rest.is_empty() {
        out.push(shelf(if out.len() == others { ALL_CHANNELS } else { MORE }, rest));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_single_channels_name() {
        assert_eq!(plain_name("tv", "IT: Rai 1 ᴿᴬᵂ"), "Rai 1");
        assert_eq!(plain_name("tv", "DK - TV2 Sport ᴿᴬᵂ"), "TV2 Sport");
        assert_eq!(plain_name("tv", "Local 7"), "Local 7");
        // A film keeps whatever name it has.
        assert_eq!(plain_name("movie", "IT: Chapter Two"), "IT: Chapter Two");
    }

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

    fn plain_list(names: &[&str]) -> Vec<Channel> {
        names.iter().enumerate().map(|(i, name)| Channel { id: i.to_string(), name: (*name).into(), ..Default::default() }).collect()
    }

    fn told(channels: &[Channel]) -> Vec<(&str, &str, &str)> {
        channels.iter().map(|channel| (channel.name.as_str(), channel.country.as_str(), channel.quality.as_str())).collect()
    }

    #[test]
    fn headings_and_countries_leave_the_names() {
        let tidied = tidy(plain_list(&[
            "##### ITALY #####", "IT: Rai 1 ᴴᴰ", "Canale 5", "=== SPORTS ===", "US| ESPN 4K", "DK - TV2 Sport ᴿᴬᵂ", "▬▬ UK ▬▬",
            "UK: Sky Sports F1 FHD (backup)", "[UK] BBC One HD", "|FR| TF1 [H265]", "🇮🇹 Italia 1", "----------", "★ NEWS ★", "Euronews  ᵁᴴᴰ",
        ]));
        assert_eq!(told(&tidied), [
            ("Rai 1", "Italy", "HD"),
            ("Canale 5", "Italy", ""),
            ("ESPN", "United States", "4K"),
            ("TV2 Sport", "Denmark", "RAW"),
            ("Sky Sports F1", "United Kingdom", "FHD"),
            ("BBC One", "United Kingdom", "HD"),
            ("TF1", "France", ""),
            ("Italia 1", "Italy", ""),
            ("Euronews", "News", "4K"),
        ]);
    }

    #[test]
    fn names_keep_what_matters() {
        let names = ["Channel 4", "Film4", "4Music", "HD Net", "CSI: Miami", "WWE Raw", "4K", "#0", "Canal+", "E!", "M*A*S*H", "Law - Order", "1+1", "Movies (East)"];
        assert_eq!(told(&tidy(plain_list(&names))), names.map(|name| (name, "", "")));
        assert_eq!(told(&tidy(plain_list(&["Nova (backup)", "|UK| Sky |HD|", "4K| Love Nature"]))), [("Nova", "", "Backup"), ("Sky", "United Kingdom", "HD"), ("Love Nature", "", "4K")]);
    }

    #[test]
    fn a_word_that_many_begin_with_is_a_group() {
        let tidied = tidy(plain_list(&["AT&T: SportsNet", "AT&T: Ball", "AT&T: News"]));
        assert_eq!(told(&tidied), [("SportsNet", "AT&T", ""), ("Ball", "AT&T", ""), ("News", "AT&T", "")]);
        // (Under a heading it stays in the name.)
        let tidied = tidy(plain_list(&["## USA ##", "AT&T: SportsNet", "AT&T: Ball", "AT&T: News"]));
        assert_eq!(told(&tidied)[0], ("AT&T: SportsNet", "United States", ""));
    }

    #[test]
    fn qualities_stand_side_by_side_and_shared_pictures_say_nothing() {
        let mut all = plain_list(&["Rai 1 SD", "Rai 2", "Rai 1 4K", "Rai 3", "Rai 4", "Rai 1 (backup)", "Rai 1 HD", "Rai 5"]);
        for channel in &mut all {
            channel.logo = if channel.name == "Rai 2" { "own".into() } else { "addon".into() };
        }
        let tidied = tidy(all);
        assert_eq!(tidied.iter().map(|channel| channel.quality.as_str()).collect::<Vec<_>>(), ["4K", "HD", "SD", "Backup", "", "", "", ""]);
        assert_eq!(tidied.iter().filter(|channel| channel.own_logo).map(|channel| channel.name.as_str()).collect::<Vec<_>>(), ["Rai 2"]);
    }

    #[test]
    fn two_teams_never_look_the_same() {
        for (a, b) in [("Foxes", "Bears"), ("Silkeborg", "AaB"), ("Arsenal", "Liverpool"), ("AGF", "Randers"), ("Juventus", "Newcastle")] {
            let (home, guest) = two_colours(a, b);
            let far: i32 = home.iter().zip(guest).map(|(one, other)| (i32::from(*one) - i32::from(other)).pow(2)).sum();
            assert!(far > 60 * 60, "{a} {b} {home:?} {guest:?}");
        }
        assert_eq!(two_colours("Brøndby", "FC København"), (team_colour("Brøndby"), team_colour("FC København")));
    }

    #[test]
    fn who_plays_against_whom() {
        let found = |title: &str| teams(title).map(|(a, b)| format!("{a}|{b}"));
        assert_eq!(found("Fodbold: Brøndby IF – FC København (K)").as_deref(), Some("Brøndby IF|FC København"));
        assert_eq!(found("Superliga - runde 18: AGF - OB, direkte").as_deref(), Some("AGF|OB"));
        assert_eq!(found("Arsenal v Chelsea").as_deref(), Some("Arsenal|Chelsea"));
        assert_eq!(found("NBA: Lakers @ Celtics").as_deref(), Some("Lakers|Celtics"));
        assert_eq!(found("NBA Basketball: Boston Celtics at Miami Heat").as_deref(), Some("Boston Celtics|Miami Heat"));
        assert_eq!(found("Håndbold: Danmark mod Norge, 2. halvleg").as_deref(), Some("Danmark|Norge"));
        for none in ["Sportsnyhederne", "Tour de France - Fodbold", "Sport - studio", "a - b"] {
            assert_eq!(found(none), None, "{none}");
        }
        assert_eq!(team_colour("Brøndby IF"), [250, 200, 0]);
        assert_eq!(team_colour("Bobslay"), team_colour("bobslay"));
    }

    #[test]
    fn favourites_then_sports_then_the_groups() {
        let tidied = tidy(plain_list(&["## IT ##", "Rai 1", "Rai Sport", "Rai 3", "## UK ##", "BBC One", "Sky Sports", "Eurosport", "## FR ##", "TF1"]));
        let rows = shelves(&tidied, |id| id == "1");
        assert_eq!(rows.iter().map(|row| (row.title.as_str(), row.channels.len())).collect::<Vec<_>>(), [(FAVORITES, 1), (SPORTS, 3), ("Italy", 3), ("United Kingdom", 3), (MORE, 1)]);
        let rows = shelves(&plain_list(&["One", "Two"]), |_| false);
        assert_eq!(rows, [Shelf { title: ALL_CHANNELS.into(), channels: vec![0, 1] }]);
        let mut with = plain_list(&["One", "Two", "Three"]);
        with[0].genres = vec!["News".into()];
        with[1].genres = vec!["Sports".into()];
        assert_eq!(shelves(&with, |_| false).iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), [SPORTS, "News", MORE]);
        // The list's own order, not which has the most.
        let mut sorted = plain_list(&["DR1", "Film A", "Film B", "Sporten", "Jul"]);
        for (channel, group) in sorted.iter_mut().zip(["Dansk TV", "Film", "Film", "Sport", "Jul"]) {
            channel.genres = vec![group.into()];
        }
        assert_eq!(groups_of(&sorted), ["Dansk TV", "Film", "Sport", "Jul"]);
        assert_eq!(shelves(&sorted, |_| false).iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Sport", "Dansk TV", "Film", "Jul"]);
    }
}
