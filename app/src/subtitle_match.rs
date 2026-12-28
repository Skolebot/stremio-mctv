//! Finds by how much subtitles are off, by comparing when their lines show with when those inside
//! the film do. What the lines say doesn't matter: people speak at the same moments in every
//! language.

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

pub type Lines = Vec<(f64, f64)>;

/// How long a film's index is waited for.
const PATIENCE: Duration = Duration::from_secs(10);
/// The timeline is cut into pieces this long, in seconds.
const PIECE: f64 = 0.1;
/// More than this, in pieces, isn't the same film.
const FURTHEST: i64 = 900;
/// Fewer lines than this can fit by chance; signs and songs alone say little.
const FEWEST: usize = 25;
/// What a film's subtitles are made for: 23.976, 24 and 25 pictures a second.
const SPEEDS: [f64; 7] = [1.0, 25.0 / 23.976, 23.976 / 25.0, 25.0 / 24.0, 24.0 / 25.0, 24.0 / 23.976, 23.976 / 24.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Milliseconds to add.
    pub delay: i64,
    pub speed: f64,
}

struct Film {
    since: Instant,
    /// None: not known yet.
    own: Option<Vec<Lines>>,
}

static FILM: Mutex<Option<Film>> = Mutex::new(None);

fn film() -> MutexGuard<'static, Option<Film>> {
    FILM.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Another film begins.
pub fn begin() {
    *film() = Some(Film { since: Instant::now(), own: None });
}

pub fn film_has(tracks: Vec<Lines>) {
    let lines = tracks.iter().map(Vec::len).max().unwrap_or(0);
    tracing::info!(tracks = tracks.len(), lines, "the film's own subtitles");
    if let Some(film) = &mut *film() {
        film.own = Some(tracks);
    }
}

/// Whether there's something to compare with; None as long as nobody knows.
pub fn ready() -> Option<bool> {
    let film = film();
    let film = film.as_ref()?;
    match &film.own {
        Some(tracks) => Some(tracks.iter().any(|lines| lines.len() >= FEWEST)),
        None => (film.since.elapsed() > PATIENCE).then_some(false),
    }
}

/// Fetches the subtitles behind this link and compares them with the film's own.
pub async fn compare(link: &str) -> Option<Fit> {
    let own = film().as_ref()?.own.clone()?;
    let began = Instant::now();
    let text = match fetch(link).await {
        Ok(text) => text,
        Err(error) => {
            tracing::info!(%error, "the subtitles couldn't be read to compare them");
            return None;
        }
    };
    let found = tokio::task::spawn_blocking(move || {
        let lines = read(&text);
        own.iter()
            .filter(|own| own.len() >= FEWEST)
            .filter_map(|own| fit(&lines, own))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    })
    .await
    .ok()?;
    tracing::info!(
        found = found.is_some(),
        delay_ms = found.map_or(0, |(fit, _)| fit.delay),
        speed = found.map_or(1.0, |(fit, _)| fit.speed),
        sure = found.map_or(0.0, |(_, sure)| sure),
        elapsed_ms = began.elapsed().as_millis(),
        "subtitles compared with the film's own"
    );
    found.map(|(fit, _)| fit)
}

async fn fetch(link: &str) -> Result<String, String> {
    let words = |error: reqwest::Error| error.without_url().to_string();
    let client = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent("libmpv").build().map_err(words)?;
    let bytes = client.get(link).send().await.and_then(reqwest::Response::error_for_status).map_err(words)?.bytes().await.map_err(words)?;
    // (Whichever way the letters are written, the times are plain.)
    Ok(match bytes.get(..2) {
        Some([0xFF, 0xFE]) => bytes.chunks_exact(2).map(|pair| char::from(pair[0])).collect(),
        Some([0xFE, 0xFF]) => bytes.chunks_exact(2).map(|pair| char::from(pair[1])).collect(),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// "01:02:03,456", "02:03.456" or "1:02:03.45".
fn time(text: &str) -> Option<f64> {
    let mut sum = 0.0;
    for part in text.trim().replace(',', ".").split(':') {
        sum = sum * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(sum)
}

/// When the lines of SRT, WebVTT or ASS subtitles show.
fn read(text: &str) -> Lines {
    let mut lines: Lines = text
        .lines()
        .filter_map(|line| {
            if let Some((from, to)) = line.split_once("-->") {
                return Some((time(from)?, time(to.split_whitespace().next()?)?));
            }
            let mut parts = line.strip_prefix("Dialogue:")?.split(',');
            Some((time(parts.nth(1)?)?, time(parts.next()?)?))
        })
        .filter(|(from, to)| to > from && to - from < 30.0)
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines
}

/// The timeline as bits: one where a line shows.
fn bits(lines: &[(f64, f64)], speed: f64, pieces: usize) -> Vec<u64> {
    let mut bits = vec![0u64; pieces.div_ceil(64)];
    for (from, to) in lines {
        let from = (from * speed / PIECE).round().max(0.0) as usize;
        let to = ((to * speed / PIECE).round().max(0.0) as usize).min(pieces);
        for piece in from..to {
            bits[piece / 64] |= 1 << (piece % 64);
        }
    }
    bits
}

/// How many pieces both have, when `a` is moved by so many.
fn shared(a: &[u64], b: &[u64], by: i64) -> u32 {
    let words = (by.unsigned_abs() / 64) as usize;
    let rest = (by.unsigned_abs() % 64) as u32;
    // Moving `a` up is moving `b` down.
    let (up, stays) = if by >= 0 { (a, b) } else { (b, a) };
    stays
        .iter()
        .enumerate()
        .skip(words)
        .map(|(index, word)| {
            let at = index - words;
            let low = up.get(at).copied().unwrap_or(0) << rest;
            let high = if rest > 0 && at > 0 { up[at - 1] >> (64 - rest) } else { 0 };
            (word & (low | high)).count_ones()
        })
        .sum()
}

/// What makes `lines` show when `own` do, and how sure that is; nothing when they aren't alike.
fn fit(lines: &[(f64, f64)], own: &[(f64, f64)]) -> Option<(Fit, f64)> {
    if lines.len() < FEWEST || own.len() < FEWEST {
        return None;
    }
    let end = |lines: &[(f64, f64)]| lines.last().map_or(0.0, |line| line.1);
    let pieces = ((end(lines) * 1.05).max(end(own)) / PIECE) as usize + 128;
    if pieces > 1_000_000 {
        return None;
    }
    let count = |bits: &[u64]| bits.iter().map(|word| word.count_ones()).sum::<u32>();
    let there = bits(own, 1.0, pieces);
    let mut best = (0.0, 0i64, 1.0);
    let mut others = Vec::new();
    for speed in SPEEDS {
        let ours = bits(lines, speed, pieces);
        // The smaller of the two could fit wholly: signs in one and all the talk in the other.
        let most = f64::from(count(&ours)) + f64::from(count(&there));
        for by in -FURTHEST..=FURTHEST {
            let score = 2.0 * f64::from(shared(&ours, &there, by)) / most.max(1.0);
            // (As it is, is as good as anything that's hardly better.)
            let score = if speed == 1.0 { score * 1.01 } else { score };
            others.push(score);
            if score > best.0 {
                best = (score, by, speed);
            }
        }
    }
    let (score, by, speed) = best;
    // Any two timelines share something. The right place stands out from all the others.
    let usual = others.iter().sum::<f64>() / others.len() as f64;
    let spread = (others.iter().map(|score| (score - usual).powi(2)).sum::<f64>() / others.len() as f64).sqrt();
    let sure = (score - usual) / spread.max(1e-9);
    if score < 0.5 || sure < 6.0 {
        return None;
    }
    // To the hundredth: how far each line is from the one it belongs to, and the middle of that.
    let rough = by as f64 * PIECE;
    let mut off: Vec<f64> = lines
        .iter()
        .filter_map(|(from, _)| {
            let from = from * speed + rough;
            let next = own.partition_point(|(other, _)| *other < from);
            [next.checked_sub(1), Some(next)]
                .into_iter()
                .flatten()
                .filter_map(|index| own.get(index).map(|(other, _)| other - from))
                .filter(|off| off.abs() < 0.5)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        })
        .collect();
    off.sort_by(f64::total_cmp);
    let fine = off.get(off.len() / 2).copied().unwrap_or(0.0);
    let delay = ((rough + fine) * 1000.0).round() as i64;
    Some((Fit { delay, speed }, sure))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Talk as in a film: lines of all lengths with pauses of all lengths.
    fn talk(count: usize, mut seed: u32) -> Lines {
        let mut next = |from: f64, to: f64| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            from + f64::from(seed >> 16 & 0x7FFF) / 32_768.0 * (to - from)
        };
        let mut at = 20.0;
        (0..count)
            .map(|_| {
                at += if next(0.0, 1.0) > 0.85 { next(5.0, 40.0) } else { next(0.1, 3.0) };
                let from = at;
                at += next(0.8, 5.0);
                (from, at)
            })
            .collect()
    }

    /// Somebody else's: cut a little differently, some lines joined, some left out.
    fn another(lines: &[(f64, f64)], speed: f64, by: f64) -> Lines {
        lines
            .iter()
            .enumerate()
            .filter(|(index, _)| index % 9 != 4)
            .map(|(index, (from, to))| {
                let wobble = [0.0, 0.12, -0.08, 0.05][index % 4];
                ((from + wobble) * speed + by, (to + wobble * 2.0) * speed + by)
            })
            .collect()
    }

    #[test]
    fn times_of_all_kinds_are_read() {
        let srt = "1\r\n00:00:01,500 --> 00:00:03,000\r\nHi\r\n\r\n2\n00:01:02,000 --> 00:01:04,250 X1:1\nYou";
        assert_eq!(read(srt), [(1.5, 3.0), (62.0, 64.25)]);
        assert_eq!(read("WEBVTT\n\n01:02.500 --> 01:03.000 align:start\nHi"), [(62.5, 63.0)]);
        assert_eq!(read("Dialogue: 0,0:01:02.50,0:01:03.00,Default,,0,0,0,,Hi, you"), [(62.5, 63.0)]);
        assert!(read("nothing --> here").is_empty());
    }

    #[test]
    fn subtitles_that_are_off_are_put_right() {
        let own = talk(700, 5);
        for (speed, by) in [(1.0, 0.0), (1.0, 2.5), (1.0, -41.3), (1.0, 12.04), (25.0 / 23.976, 0.0), (23.976 / 25.0, 3.0)] {
            // Theirs is off by this, so the way back is the other way round.
            let theirs = another(&own, 1.0 / speed, -by / speed);
            let (found, sure) = fit(&theirs, &own).unwrap_or_else(|| panic!("{speed} {by}: nothing"));
            assert!((found.speed - speed).abs() < 1e-3, "{speed} {by}: {found:?}");
            assert!((found.delay as f64 / 1000.0 - by).abs() < 0.12, "{speed} {by}: {found:?} {sure}");
        }
    }

    #[test]
    fn another_films_subtitles_are_left_alone() {
        for seed in 1..12 {
            assert_eq!(fit(&talk(700, seed * 77), &talk(650, seed)), None, "{seed}");
        }
        assert_eq!(fit(&talk(10, 1), &talk(10, 1)), None);
    }

    #[test]
    fn moving_bits_is_moving_lines() {
        let (a, b) = (talk(60, 3), talk(60, 4));
        let pieces = 9000;
        let (first, second) = (bits(&a, 1.0, pieces), bits(&b, 1.0, pieces));
        for by in [-300i64, -64, -1, 0, 1, 63, 64, 65, 500] {
            let set = |bits: &[u64], at: i64| at >= 0 && (at as usize) < pieces && bits[at as usize / 64] >> (at as usize % 64) & 1 == 1;
            let slow = (0..pieces as i64).filter(|at| set(&first, at - by) && set(&second, *at)).count();
            assert_eq!(shared(&first, &second, by) as usize, slow, "{by}");
        }
    }
}
