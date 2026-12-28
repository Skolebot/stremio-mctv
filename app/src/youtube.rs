//! Asks YouTube for a trailer's video the way its own apps do: one question, one answer.
//!
//! Two apps are asked at once. One gets a small file with sound, which opens fastest; the other
//! gets a playlist, which works when the file is refused.

use std::{sync::LazyLock, time::Duration};

use reqwest::{Client, StatusCode, header};
use serde_json::{Value, json};

use crate::trailer_links::Direct;

const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
/// A card is no larger: more would only be scaled away. A page is.
const HIGHEST: u32 = 480;
const HIGHEST_LARGE: u32 = 720;

struct App {
    name: &'static str,
    number: &'static str,
    version: &'static str,
    agent: &'static str,
    device: &'static [(&'static str, &'static str)],
}

const FILE: App = App {
    name: "ANDROID",
    number: "3",
    version: "20.10.41",
    agent: "com.google.android.youtube/20.10.41 (Linux; U; Android 11) gzip",
    device: &[("osName", "Android"), ("osVersion", "11"), ("androidSdkVersion", "30")],
};
const PLAYLIST: App = App {
    name: "VISIONOS",
    number: "101",
    version: "1.02",
    agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
    device: &[("deviceMake", "Apple"), ("deviceModel", "RealityDevice17,1"), ("osName", "visionOS"), ("osVersion", "26.5.23O471")],
};

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(6))
        .pool_idle_timeout(Duration::from_secs(120))
        .build()
        .unwrap_or_default()
});

pub async fn find(url: &str, large: bool) -> Option<Direct> {
    let id = id(url)?;
    if large {
        // (The one file with sound in it is small.)
        let list = async { playlist(&answer(&PLAYLIST, id).await?, HIGHEST_LARGE).await };
        return match list.await {
            Some(found) => Some(found),
            None => file(&answer(&FILE, id).await?).await,
        };
    }
    let file = async { file(&answer(&FILE, id).await?).await };
    let playlist = async { playlist(&answer(&PLAYLIST, id).await?, HIGHEST).await };
    tokio::pin!(file, playlist);
    // The file if it comes, but nobody waits long for it when the playlist is there.
    tokio::select! {
        found = &mut file => match found {
            Some(found) => Some(found),
            None => playlist.await,
        },
        found = &mut playlist => match found {
            Some(found) => Some(tokio::time::timeout(Duration::from_millis(150), file).await.ok().flatten().unwrap_or(found)),
            None => file.await,
        },
    }
}

fn id(url: &str) -> Option<&str> {
    let id = url.split_once("v=")?.1.split(['&', '#']).next()?;
    (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).then_some(id)
}

async fn answer(app: &App, id: &str) -> Option<Value> {
    // The first answer to a stranger can be a no that has a visitor's number in it for next time.
    let mut visitor: Option<String> = None;
    for _ in 0..2 {
        let mut client = json!({ "clientName": app.name, "clientVersion": app.version, "hl": "en", "gl": "US" });
        for (key, value) in app.device {
            client[*key] = json!(value);
        }
        if let Some(visitor) = &visitor {
            client["visitorData"] = json!(visitor);
        }
        let mut request = CLIENT
            .post(PLAYER)
            .header(header::USER_AGENT, app.agent)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, "https://www.youtube.com")
            .header("X-YouTube-Client-Name", app.number)
            .header("X-YouTube-Client-Version", app.version);
        if let Some(visitor) = &visitor {
            request = request.header("X-Goog-Visitor-Id", visitor);
        }
        let body = json!({ "videoId": id, "context": { "client": client }, "contentCheckOk": true, "racyCheckOk": true });
        let said: Value = match request.body(body.to_string()).send().await {
            Ok(said) => serde_json::from_slice(&said.bytes().await.ok()?).ok()?,
            Err(error) => {
                tracing::debug!(app = app.name, %error, "YouTube wasn't reached");
                return None;
            }
        };
        let status = said["playabilityStatus"]["status"].as_str().unwrap_or("nothing");
        if status == "OK" {
            return Some(said);
        }
        tracing::debug!(app = app.name, status, "YouTube said no");
        visitor = Some(said["responseContext"]["visitorData"].as_str()?.to_owned());
    }
    None
}

async fn file(said: &Value) -> Option<Direct> {
    let video = small_file(said)?;
    // It may be listed and refused all the same.
    let there = CLIENT.get(&video).header(header::USER_AGENT, FILE.agent).header(header::RANGE, "bytes=0-1").send().await.ok()?;
    (there.status() == StatusCode::PARTIAL_CONTENT).then_some(Direct { video, audio: None })
}

fn small_file(said: &Value) -> Option<String> {
    said["streamingData"]["formats"]
        .as_array()?
        .iter()
        .filter(|format| format["height"].as_u64().unwrap_or(0) <= u64::from(HIGHEST))
        .filter_map(|format| Some((format["height"].as_u64()?, format["url"].as_str()?)))
        .max_by_key(|(height, _)| *height)
        .map(|(_, url)| url.to_owned())
}

async fn playlist(said: &Value, highest: u32) -> Option<Direct> {
    let all = said["streamingData"]["hlsManifestUrl"].as_str()?;
    let list = CLIENT.get(all).send().await.ok()?.error_for_status().ok()?.text().await.ok()?;
    // FFmpeg would open every size in it before it starts, so it gets just one.
    one_of(&list, highest)
}

/// The value of `name` in a playlist's line.
fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = line.split_once(':')?.1;
    while let Some((key, after)) = rest.split_once('=') {
        let (found, after) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => (after.split(',').next()?, after.split_once(',').map_or("", |(_, after)| after)),
        };
        if key.trim_start_matches(',').trim() == name {
            return Some(found);
        }
        rest = after;
    }
    None
}

fn one_of(list: &str, highest: u32) -> Option<Direct> {
    let mut best: Option<(u32, &str, &str)> = None;
    let mut lines = list.lines();
    while let Some(line) = lines.next() {
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let video = lines.next()?.trim();
        let height = value(line, "RESOLUTION").and_then(|size| size.split_once('x')?.1.parse().ok()).unwrap_or(0);
        let fits = height <= highest && value(line, "CODECS").is_some_and(|codecs| codecs.contains("avc1"));
        if fits && best.is_none_or(|(before, ..)| height > before) {
            best = Some((height, video, value(line, "AUDIO").unwrap_or_default()));
        }
    }
    let (_, video, group) = best?;
    let audio = list
        .lines()
        .filter(|line| line.starts_with("#EXT-X-MEDIA:") && value(line, "GROUP-ID") == Some(group))
        .filter(|line| value(line, "TYPE") == Some("AUDIO"))
        .max_by_key(|line| value(line, "DEFAULT") == Some("YES"))
        .and_then(|line| value(line, "URI"));
    Some(Direct { video: video.to_owned(), audio: audio.map(str::to_owned) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_videos_id() {
        assert_eq!(id("https://www.youtube.com/watch?v=abc_DEF-123&t=3"), Some("abc_DEF-123"));
        assert_eq!(id("https://www.youtube.com/watch?v=short"), None);
        assert_eq!(id("https://www.youtube.com/watch?v=\"},\"a\":\"b"), None);
    }

    #[test]
    fn the_largest_small_one_with_its_sound() {
        let list = r#"#EXTM3U
#EXT-X-MEDIA:URI="https://a/low",TYPE=AUDIO,GROUP-ID="233",NAME="Default",DEFAULT=YES
#EXT-X-MEDIA:URI="https://a/dub",TYPE=AUDIO,GROUP-ID="234",NAME="Dub, one",DEFAULT=NO
#EXT-X-MEDIA:URI="https://a/high",TYPE=AUDIO,GROUP-ID="234",NAME="Default",DEFAULT=YES
#EXT-X-STREAM-INF:BANDWIDTH=9,CODECS="avc1.4D401E,mp4a.40.2",RESOLUTION=640x360,AUDIO="233"
https://v/360
#EXT-X-STREAM-INF:BANDWIDTH=12,CODECS="avc1.4D401F,mp4a.40.2",RESOLUTION=854x480,AUDIO="234"
https://v/480
#EXT-X-STREAM-INF:BANDWIDTH=11,CODECS="vp09.00.30.08,mp4a.40.2",RESOLUTION=854x480,AUDIO="234"
https://v/480vp9
#EXT-X-STREAM-INF:BANDWIDTH=30,CODECS="avc1.64001F,mp4a.40.2",RESOLUTION=1280x720,AUDIO="234"
https://v/720
"#;
        assert_eq!(one_of(list, 480), Some(Direct { video: "https://v/480".into(), audio: Some("https://a/high".into()) }));
        assert_eq!(one_of("#EXTM3U", 480), None);
        let said = json!({"streamingData": {"formats": [
            {"height": 360, "url": "https://f/18"}, {"height": 720, "url": "https://f/22"}, {"height": 480, "signatureCipher": "s"}
        ]}});
        assert_eq!(small_file(&said).as_deref(), Some("https://f/18"));
    }

    /// `TRAILER=<id> cargo test asks_youtube -- --nocapture`
    #[tokio::test]
    async fn asks_youtube() {
        let Ok(id) = std::env::var("TRAILER") else { return };
        let url = format!("https://www.youtube.com/watch?v={id}");
        for app in [&FILE, &PLAYLIST] {
            let began = std::time::Instant::now();
            let said = answer(app, &id).await;
            println!("{}: answered {} in {:?}", app.name, said.is_some(), began.elapsed());
        }
        for _ in 0..2 {
            let began = std::time::Instant::now();
            let found = find(&url, false).await;
            println!("found {} (its own sound: {}) in {:?}", found.is_some(), found.is_some_and(|f| f.audio.is_some()), began.elapsed());
        }
    }
}
