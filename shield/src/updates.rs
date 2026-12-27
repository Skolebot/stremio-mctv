//! New versions of the app: looks at our own page on GitHub now and then, fetches the file, checks that it is what GitHub
//! says it is, and then says so. Android asks before anything is put in. One switch in the settings turns it off.

use crate::{app, env};
use serde::Deserialize;
use std::{path::PathBuf, time::Duration};

const LIST: &str = "https://api.github.com/repos/Skolebot/stremio-mctv/releases?per_page=30";
const PAGES: &str = "https://github.com/Skolebot/stremio-mctv/releases/download/";
const FILE: &str = "Stremio-TV-Shield.apk";
/// (The PC app's versions are on the same page.)
const TAG: &str = "shield-v";
const MOST: u64 = 300 << 20;

type Version = (u32, u32, u32);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    version: Version,
    link: String,
    size: u64,
    sum: String,
}

fn version(text: &str) -> Option<Version> {
    let mut parts = text.trim().split('.').map(|part| part.parse::<u32>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn newest(list: &[Release], than: Version) -> Option<Found> {
    list.iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| {
            let version = version(release.tag_name.strip_prefix(TAG)?)?;
            let file = release.assets.iter().find(|asset| asset.name == FILE)?;
            let sum = file.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
            let fits = sum.len() == 64 && sum.bytes().all(|byte| byte.is_ascii_hexdigit()) && file.size <= MOST && file.browser_download_url.starts_with(PAGES);
            (version > than && fits).then(|| Found { version, link: file.browser_download_url.clone(), size: file.size, sum })
        })
        .max_by_key(|found| found.version)
}

fn folder() -> PathBuf {
    env::home().join("updates")
}

/// Begins to look, now and every six hours. `wanted`: whether the switch is on.
pub fn begin(wanted: fn() -> bool) {
    // To see on a computer how it looks: a new version after so many seconds.
    #[cfg(all(debug_assertions, not(target_os = "android")))]
    if let Some(wait) = std::env::var("TV_UPDATE").ok().and_then(|wait| wait.parse().ok()) {
        env::spawn(async move {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            app::later(|tv| tv.update_came("0.3.1".to_owned(), String::new()));
        });
        return;
    }
    env::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            if wanted() {
                match look().await {
                    Ok(Some((name, file))) => app::later(move |tv| tv.update_came(name, file)),
                    Ok(None) => {}
                    Err(why) => tracing::warn!(why, "could not look for a new version"),
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// What is new, once it lies here whole.
async fn look() -> Result<Option<(String, String)>, String> {
    let plain = |error: reqwest::Error| error.without_url().to_string();
    // (To try it out an older version can be pretended. It can't lead anywhere else than to our own newest one.)
    let pretended = std::fs::read_to_string(env::home().join("pretend-version")).ok().and_then(|text| version(&text));
    let this = pretended.or_else(|| version(env!("CARGO_PKG_VERSION"))).unwrap_or_default();
    let answer = env::client().get(LIST).header("Accept", "application/vnd.github+json").send().await.and_then(reqwest::Response::error_for_status).map_err(plain)?;
    let list: Vec<Release> = serde_json::from_slice(&answer.bytes().await.map_err(plain)?).map_err(|error| error.to_string())?;
    let Some(found) = newest(&list, this) else {
        // (What was fetched for this version isn't needed any more.)
        let _ = std::fs::remove_dir_all(folder());
        return Ok(None);
    };
    let name = format!("{}.{}.{}", found.version.0, found.version.1, found.version.2);
    let file = folder().join(format!("Stremio-TV-{name}.apk"));
    if !is(&file, &found.sum) {
        let _ = std::fs::remove_dir_all(folder());
        std::fs::create_dir_all(folder()).map_err(|error| error.to_string())?;
        fetch(&found, &file).await?;
        if !is(&file, &found.sum) {
            let _ = std::fs::remove_file(&file);
            return Err("the file isn't what GitHub says it is".to_owned());
        }
    }
    tracing::info!(name, "a new version is here");
    Ok(Some((name, file.to_string_lossy().into_owned())))
}

async fn fetch(found: &Found, file: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    let plain = |error: reqwest::Error| error.without_url().to_string();
    let mut answer = env::client().get(&found.link).timeout(Duration::from_secs(1800)).send().await.and_then(reqwest::Response::error_for_status).map_err(plain)?;
    let mut to = std::fs::File::create(file).map_err(|error| error.to_string())?;
    let mut many = 0u64;
    while let Some(part) = answer.chunk().await.map_err(plain)? {
        many += part.len() as u64;
        if many > found.size {
            return Err("the file is larger than it should be".to_owned());
        }
        to.write_all(&part).map_err(|error| error.to_string())?;
    }
    to.sync_all().map_err(|error| error.to_string())
}

fn is(file: &std::path::Path, sum: &str) -> bool {
    use sha2::Digest;
    let Ok(mut from) = std::fs::File::open(file) else { return false };
    let mut hash = sha2::Sha256::new();
    std::io::copy(&mut from, &mut hash).is_ok() && hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect::<String>() == sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_newer_ones() {
        let release = |tag: &str, link: &str| Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset { name: FILE.into(), size: 5, browser_download_url: format!("{link}{tag}/{FILE}"), digest: Some(format!("sha256:{}", "a".repeat(64))) }],
        };
        let list = [release("v1.4.2", PAGES), release("shield-v0.3.0", PAGES), release("shield-v0.10.0", PAGES), release("shield-v9.0.0", "https://example.com/")];
        assert_eq!(newest(&list, (0, 3, 0)).map(|found| found.version), Some((0, 10, 0)));
        assert_eq!(newest(&list, (0, 10, 0)), None);
    }
}
