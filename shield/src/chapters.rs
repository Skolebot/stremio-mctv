//! The chapters of a film file on the web: Matroska/WebM and MP4. Only a few small pieces of the file are read.
//! (The reading of bytes takes any reader, as in `playback-mpv/src/keyframes.rs`; the web is at the end.)

use crate::env;
use reqwest::{StatusCode, header};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chapter {
    /// Milliseconds into the film.
    pub at: u64,
    pub name: String,
}

/// Part of a file: from where, how much. Fewer bytes come back at its end.
type Read<'a> = dyn Fn(u64, u64) -> Result<Vec<u8>, String> + 'a;

const STEP: u64 = 32 * 1024;
/// The samples of an MP4's chapter track are a few letters each.
const SMALL_STEP: u64 = 4 * 1024;
/// A longer list isn't one of chapters.
const LONGEST: u64 = 1 << 20;
const MOST_PARTS: usize = 64;
const MOST_CHAPTERS: usize = 200;
const MOST_LETTERS: usize = 100;
const DEEPEST: usize = 8;
const BUDGET: u64 = 3 << 20;
const PATIENCE: Duration = Duration::from_secs(12);

/// Whether a chapter's name says that it's the opening, a recap or the credits. (As the PC app's player decides it.)
pub fn kind(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if says(&["recap", "previously"]) {
        Some("recap")
    } else if says(&["intro", "opening"]) {
        Some("intro")
    } else if says(&["outro", "credit", "ending"]) {
        Some("credits")
    } else {
        None
    }
}

/// What the file says, whatever it is.
fn read_chapters(read: &Read) -> Result<Vec<Chapter>, String> {
    let mut file = Window { read, at: 0, bytes: Vec::new() };
    let start = file.get(0, 12, STEP)?;
    let found = if start.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        matroska(&mut file)?
    } else if start.get(4..8) == Some(b"ftyp") {
        mp4(&mut file)?
    } else {
        return Err("neither Matroska nor MP4".to_owned());
    };
    Ok(tidy(found))
}

/// A name that says nothing: a number, a time, or "Chapter" and a number.
fn says_nothing(name: &str) -> bool {
    let name = name.to_lowercase();
    let rest = name.strip_prefix("chapter").unwrap_or(&name);
    rest.chars().all(|c| c.is_ascii_digit() || " #:.,".contains(c))
}

/// In order, one at each time, with names to show. None at all when they're no help.
fn tidy(mut found: Vec<Chapter>) -> Vec<Chapter> {
    for one in &mut found {
        let name: String = one.name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MOST_LETTERS).collect();
        one.name = name.trim().to_owned();
    }
    found.sort_by_key(|one| one.at);
    // (A part and its first piece begin together: the name that says more stays.)
    let worth = |name: &str| (kind(name).is_some(), !says_nothing(name));
    found.dedup_by(|next, kept| {
        let same = next.at == kept.at;
        if same && worth(&next.name) > worth(&kept.name) {
            std::mem::swap(&mut next.name, &mut kept.name);
        }
        same
    });
    found.truncate(MOST_CHAPTERS);
    if found.len() < 2 || found.iter().all(|one| one.at < 60_000) {
        return Vec::new();
    }
    for (number, one) in found.iter_mut().enumerate() {
        if says_nothing(&one.name) {
            one.name = format!("Chapter {}", number + 1);
        }
    }
    found
}

/// The last piece that was read, for what stands close together.
struct Window<'a> {
    read: &'a Read<'a>,
    at: u64,
    bytes: Vec<u8>,
}

impl Window<'_> {
    /// Up to `len` bytes from `at`: fewer at the file's end. At least `step` are read at a time.
    fn get(&mut self, at: u64, len: u64, step: u64) -> Result<&[u8], String> {
        let end = at.checked_add(len).ok_or("a broken size")?;
        if at < self.at || end > self.at + self.bytes.len() as u64 {
            self.bytes = (self.read)(at, len.max(step))?;
            self.at = at;
        }
        let from = ((at - self.at) as usize).min(self.bytes.len());
        let to = from.saturating_add(len as usize).min(self.bytes.len());
        Ok(&self.bytes[from..to])
    }

    /// A piece that has to be here whole.
    fn whole(&mut self, at: u64, len: u64) -> Result<Vec<u8>, String> {
        if len > LONGEST {
            return Err("a part is too long".to_owned());
        }
        let bytes = self.get(at, len, SMALL_STEP)?;
        if (bytes.len() as u64) < len {
            return Err("a part is cut off".to_owned());
        }
        Ok(bytes.to_vec())
    }
}

// Matroska

const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const CHAPTERS: u32 = 0x1043_A770;
const CLUSTER: u32 = 0x1F43_B675;

struct Element {
    id: u32,
    /// None: it doesn't say (a live recording).
    size: Option<u64>,
    /// How long its name and size are.
    own: usize,
}

/// A number that says its own length in its first bits. (`strip`ped and all ones: "unknown".)
fn vint(bytes: &[u8], at: usize, strip: bool) -> Option<(Option<u64>, usize)> {
    let length = bytes.get(at)?.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let mut value = bytes.get(at..at + length)?.iter().fold(0u64, |sum, &b| sum << 8 | u64::from(b));
    if strip {
        let mask = (1u64 << (7 * length)) - 1;
        value &= mask;
        if value == mask {
            return Some((None, length));
        }
    }
    Some((Some(value), length))
}

fn element_head(bytes: &[u8]) -> Option<Element> {
    let (id, a) = vint(bytes, 0, false)?;
    let (size, b) = vint(bytes, a, true)?;
    // (Nothing is larger than a film: a broken file mustn't overflow the sums.)
    if size.is_some_and(|size| size > 1 << 46) {
        return None;
    }
    Some(Element { id: u32::try_from(id?).ok()?, size, own: a + b })
}

/// The parts of a piece that is here whole.
fn parts(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let part = element_head(data.get(at..)?)?;
        let from = at + part.own;
        at = from.checked_add(usize::try_from(part.size?).ok()?)?;
        Some((part.id, data.get(from..at)?))
    })
}

fn part(data: &[u8], wanted: u32) -> Option<&[u8]> {
    parts(data).find(|(id, _)| *id == wanted).map(|(_, data)| data)
}

fn uint(data: &[u8]) -> u64 {
    data.iter().take(8).fold(0, |sum, &b| sum << 8 | u64::from(b))
}

/// The inside of the part at `at`, which has to be of this kind.
fn element_at(file: &mut Window, at: u64, wanted: u32) -> Result<Vec<u8>, String> {
    let head = element_head(file.get(at, 12, STEP)?).filter(|head| head.id == wanted).ok_or("a part isn't where it should be")?;
    file.whole(at + head.own as u64, head.size.ok_or("a part without a size")?)
}

fn matroska(file: &mut Window) -> Result<Vec<Chapter>, String> {
    let first = element_head(file.get(0, 12, STEP)?).ok_or("a broken start")?;
    let mut at = first.own as u64 + first.size.ok_or("a broken start")?;
    let segment = element_head(file.get(at, 12, STEP)?).filter(|head| head.id == SEGMENT).ok_or("no segment")?;
    at += segment.own as u64;
    let base = at;
    // Where lists of what is where stand, and the chapters.
    let mut lists: Vec<u64> = Vec::new();
    let mut chapters = None;
    for _ in 0..MOST_PARTS {
        let Some(head) = element_head(file.get(at, 12, STEP)?) else { break };
        match head.id {
            SEEK_HEAD => lists.push(at),
            CHAPTERS => chapters = Some(at),
            CLUSTER => break,
            _ => {}
        }
        // (A list of what is where says it: nothing more to walk past.)
        if chapters.is_none() && head.id == SEEK_HEAD {
            chapters = sought(file, at, base, &mut lists)?;
        }
        if chapters.is_some() {
            break;
        }
        let Some(size) = head.size else { break };
        at = at.saturating_add(head.own as u64 + size);
    }
    // One list can point to another, further on.
    let mut next = 0;
    while chapters.is_none() && next < lists.len().min(4) {
        chapters = sought(file, lists[next], base, &mut lists)?;
        next += 1;
    }
    let Some(chapters) = chapters else { return Ok(Vec::new()) };
    let data = element_at(file, chapters, CHAPTERS)?;
    let flag = |edition: &[u8], id| part(edition, id).map(uint) == Some(1);
    let shown: Vec<&[u8]> = parts(&data).filter(|(id, edition)| *id == 0x45B9 && !flag(edition, 0x45BD)).map(|(_, edition)| edition).collect();
    let edition = shown.iter().find(|edition| flag(edition, 0x45DB)).or_else(|| shown.first());
    let mut found = Vec::new();
    if let Some(edition) = edition {
        atoms(edition, 0, &mut found);
    }
    Ok(found)
}

/// What the list at `at` says: where the chapters are, and other lists.
fn sought(file: &mut Window, at: u64, base: u64, lists: &mut Vec<u64>) -> Result<Option<u64>, String> {
    let list = element_at(file, at, SEEK_HEAD)?;
    let mut chapters = None;
    for (_, seek) in parts(&list).filter(|(id, _)| *id == 0x4DBB) {
        let Some(place) = part(seek, 0x53AC).map(|data| base.saturating_add(uint(data))) else { continue };
        match part(seek, 0x53AB).map(uint).and_then(|what| u32::try_from(what).ok()) {
            Some(CHAPTERS) => chapters = Some(place),
            Some(SEEK_HEAD) if !lists.contains(&place) => lists.push(place),
            _ => {}
        }
    }
    Ok(chapters)
}

/// Every chapter that isn't hidden or switched off, with those inside it.
fn atoms(data: &[u8], depth: usize, found: &mut Vec<Chapter>) {
    for (_, atom) in parts(data).filter(|(id, _)| *id == 0xB6) {
        if part(atom, 0x98).map(uint) == Some(1) || part(atom, 0x4598).map(uint) == Some(0) || found.len() >= MOST_CHAPTERS * 2 {
            continue;
        }
        let Some(start) = part(atom, 0x91).map(uint) else { continue };
        let text = |data: &[u8]| String::from_utf8_lossy(data).trim_end_matches('\0').to_owned();
        let names: Vec<(bool, String)> = parts(atom)
            .filter(|(id, _)| *id == 0x80)
            .filter_map(|(_, shown)| {
                // (A name without a language is English.)
                let language = part(shown, 0x437D).or_else(|| part(shown, 0x437C)).map(text).unwrap_or_else(|| "eng".to_owned());
                Some((language == "eng" || language == "en" || language.starts_with("en-"), text(part(shown, 0x85)?)))
            })
            .collect();
        let name = names.iter().find(|(english, _)| *english).or_else(|| names.first()).map(|(_, name)| name.clone()).unwrap_or_default();
        found.push(Chapter { at: start / 1_000_000, name });
        if depth < DEEPEST {
            atoms(atom, depth + 1, found);
        }
    }
}

// MP4

struct Boxed {
    name: [u8; 4],
    /// Where its inside begins, and where it ends.
    from: u64,
    to: u64,
}

fn be(data: &[u8], at: usize, len: usize) -> Option<u64> {
    Some(data.get(at..at.checked_add(len)?)?.iter().fold(0, |sum, &b| sum << 8 | u64::from(b)))
}

/// A box's name, its whole size (nought: to the end) and how long its own head is.
fn box_head(data: &[u8]) -> Option<([u8; 4], u64, u64)> {
    let size = be(data, 0, 4)?;
    let name = data.get(4..8)?.try_into().ok()?;
    if size == 1 {
        let large = be(data, 8, 8)?;
        return (16..1 << 46).contains(&large).then_some((name, large, 16));
    }
    (size == 0 || size >= 8).then_some((name, size, 8))
}

/// The boxes between two places, by their heads only.
fn boxes(file: &mut Window, from: u64, to: u64) -> Result<Vec<Boxed>, String> {
    let mut at = from;
    let mut found = Vec::new();
    while found.len() < MOST_PARTS && at.saturating_add(8) <= to {
        let Some((name, size, own)) = box_head(file.get(at, 16, STEP)?) else { break };
        let end = if size == 0 { to } else { at.saturating_add(size).min(to) };
        if at + own > end {
            break;
        }
        found.push(Boxed { name, from: at + own, to: end });
        // (Nothing is wanted that comes after the film's list.)
        if &name == b"moov" {
            break;
        }
        at = end;
    }
    Ok(found)
}

/// The boxes of a piece that is here whole.
fn pieces(data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (name, size, own) = box_head(data.get(at..)?)?;
        let from = at + own as usize;
        at = if size == 0 { data.len() } else { at.checked_add(usize::try_from(size).ok()?)? };
        Some((name, data.get(from..at)?))
    })
}

fn inside<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, wanted| pieces(data).find(|(name, _)| name == *wanted).map(|(_, inside)| inside))
}

fn mp4(file: &mut Window) -> Result<Vec<Chapter>, String> {
    let top = boxes(file, 0, u64::MAX)?;
    let moov = top.iter().find(|one| &one.name == b"moov").ok_or("no list in the film")?;
    let moov = boxes(file, moov.from, moov.to)?;
    // Nero's way: all of them in one small box.
    let mut listed = Vec::new();
    if let Some(udta) = moov.iter().find(|one| &one.name == b"udta")
        && let Some(chpl) = boxes(file, udta.from, udta.to)?.iter().find(|one| &one.name == b"chpl")
    {
        listed = nero(&file.whole(chpl.from, chpl.to - chpl.from)?);
    }
    if listed.len() > 1 {
        return Ok(listed);
    }
    // QuickTime's: a track of names, which another track points to.
    let mut tracks = Vec::new();
    let mut wanted = Vec::new();
    for track in moov.iter().filter(|one| &one.name == b"trak") {
        let mut number = None;
        let mut media = None;
        for one in boxes(file, track.from, track.to)? {
            match &one.name {
                b"tkhd" => {
                    let head = file.whole(one.from, one.to - one.from)?;
                    number = be(&head, if head.first() == Some(&1) { 20 } else { 12 }, 4);
                }
                b"tref" => {
                    let refs = file.whole(one.from, one.to - one.from)?;
                    for (_, numbers) in pieces(&refs).filter(|(name, _)| name == b"chap") {
                        wanted.extend(numbers.chunks_exact(4).filter_map(|four| be(four, 0, 4)));
                    }
                }
                b"mdia" => media = Some((one.from, one.to)),
                _ => {}
            }
        }
        tracks.extend(number.zip(media));
    }
    let Some(&(_, (from, to))) = tracks.iter().find(|(number, _)| wanted.contains(number)) else { return Ok(listed) };
    let media = file.whole(from, to - from)?;
    named_samples(file, &media)
}

fn nero(data: &[u8]) -> Vec<Chapter> {
    let mut at = if data.first() == Some(&0) { 4 } else { 8 };
    let count = data.get(at).copied().unwrap_or(0);
    at += 1;
    let mut found = Vec::new();
    for _ in 0..count {
        let Some(start) = be(data, at, 8) else { break };
        let Some(&length) = data.get(at + 8) else { break };
        let Some(name) = data.get(at + 9..at + 9 + usize::from(length)) else { break };
        // (In ten-millionths of a second.)
        found.push(Chapter { at: start / 10_000, name: String::from_utf8_lossy(name).into_owned() });
        at += 9 + usize::from(length);
    }
    found
}

/// A chapter track: each sample is a name, and begins where the chapter does.
fn named_samples(file: &mut Window, media: &[u8]) -> Result<Vec<Chapter>, String> {
    let header = inside(media, &[b"mdhd"]).ok_or("no clock")?;
    let scale = be(header, if header.first() == Some(&1) { 20 } else { 12 }, 4).filter(|scale| *scale > 0).ok_or("no clock")?;
    let table = inside(media, &[b"minf", b"stbl"]).ok_or("no samples")?;
    // A table's rows after its version, flags and length.
    let rows = |name: &[u8; 4], width: usize| inside(table, &[name]).and_then(|data| data.get(8..)).unwrap_or_default().chunks_exact(width);
    let places: Vec<u64> = match inside(table, &[b"stco"]) {
        Some(_) => rows(b"stco", 4).filter_map(|row| be(row, 0, 4)).collect(),
        None => rows(b"co64", 8).filter_map(|row| be(row, 0, 8)).collect(),
    };
    let runs: Vec<(u64, u64)> = rows(b"stsc", 12).filter_map(|row| Some((be(row, 0, 4)?, be(row, 4, 4)?))).collect();
    let sizes = inside(table, &[b"stsz"]).ok_or("no sizes")?;
    let same = be(sizes, 4, 4).unwrap_or(0);
    let count = (be(sizes, 8, 4).unwrap_or(0) as usize).min(MOST_CHAPTERS);
    let lengths = rows(b"stts", 8).filter_map(|row| Some((be(row, 0, 4)?, be(row, 4, 4)?)));
    let mut lengths = lengths.flat_map(|(count, long)| std::iter::repeat_n(long, count.min(MOST_CHAPTERS as u64) as usize));

    let mut found = Vec::new();
    let mut clock = 0u64;
    let mut run = 0;
    'all: for (chunk, &start) in places.iter().enumerate() {
        while runs.get(run + 1).is_some_and(|next| next.0 as usize <= chunk + 1) {
            run += 1;
        }
        let mut place = start;
        for _ in 0..runs.get(run).map_or(0, |run| run.1) {
            if found.len() >= count {
                break 'all;
            }
            let size = if same > 0 { Some(same) } else { be(sizes, 12 + found.len() * 4, 4) };
            let Some(size) = size else { break 'all };
            // Two bytes say how long the name is; more may follow it.
            let sample = file.get(place, size.min(4 * MOST_LETTERS as u64 + 2), SMALL_STEP)?;
            let length = be(sample, 0, 2).unwrap_or(0) as usize;
            let name = sample.get(2..).unwrap_or_default();
            found.push(Chapter { at: clock.saturating_mul(1000) / scale, name: letters(&name[..length.min(name.len())]) });
            clock = clock.saturating_add(lengths.next().unwrap_or(0));
            place = place.saturating_add(size);
        }
    }
    Ok(found)
}

/// UTF-8, or UTF-16 where it begins with the mark for that.
fn letters(data: &[u8]) -> String {
    let wide = |two: fn([u8; 2]) -> u16| String::from_utf16_lossy(&data[2..].chunks_exact(2).map(|pair| two([pair[0], pair[1]])).collect::<Vec<_>>());
    match data {
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        _ => String::from_utf8_lossy(data).into_owned(),
    }
}

// The web

struct Web {
    link: String,
    headers: header::HeaderMap,
    until: Instant,
    /// Bytes that may still be read.
    left: u64,
    tried_again: bool,
}

enum Lost {
    /// The connection: worth another try.
    Way,
    For(&'static str),
}

impl Web {
    async fn read(&mut self, from: u64, len: u64) -> Result<Vec<u8>, String> {
        let len = len.min(self.left);
        if len == 0 {
            return Err("too much to read".to_owned());
        }
        loop {
            let patience = self.until.saturating_duration_since(Instant::now());
            let answer = tokio::time::timeout(patience, self.once(from, len)).await.map_err(|_| "it took too long")?;
            match answer {
                Ok(bytes) => {
                    self.left -= bytes.len() as u64;
                    return Ok(bytes);
                }
                Err(Lost::Way) if !self.tried_again => self.tried_again = true,
                Err(Lost::Way) => return Err("no answer".to_owned()),
                Err(Lost::For(why)) => return Err(why.to_owned()),
            }
        }
    }

    async fn once(&mut self, from: u64, len: u64) -> Result<Vec<u8>, Lost> {
        let range = format!("bytes={from}-{}", from.saturating_add(len - 1));
        let asked = env::client().get(&self.link).headers(self.headers.clone()).header(header::RANGE, range);
        let mut answer = asked.send().await.map_err(|_| Lost::Way)?;
        match answer.status() {
            StatusCode::PARTIAL_CONTENT => {}
            StatusCode::RANGE_NOT_SATISFIABLE => return Ok(Vec::new()),
            // (The whole film is on its way: it's left there.)
            StatusCode::OK => return Err(Lost::For("the server doesn't give parts")),
            _ => return Err(Lost::For("the server didn't give it")),
        }
        let begins = answer.headers().get(header::CONTENT_RANGE).and_then(|value| value.to_str().ok());
        if begins.is_some_and(|value| !value.starts_with(&format!("bytes {from}-"))) {
            return Err(Lost::For("another part came"));
        }
        // Where it was sent on to is where the rest is asked, without what is only for the first one's ears.
        let there = answer.url().clone();
        if url::Url::parse(&self.link).is_ok_and(|here| here.origin() != there.origin()) {
            for name in [header::AUTHORIZATION, header::COOKIE, header::PROXY_AUTHORIZATION] {
                self.headers.remove(name);
            }
        }
        self.link = there.into();
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < len {
            let Some(chunk) = answer.chunk().await.map_err(|_| Lost::Way)? else { break };
            bytes.extend_from_slice(&chunk);
        }
        bytes.truncate(len as usize);
        Ok(bytes)
    }
}

/// The chapters of the film behind this link; none if it has none or they can't be read.
pub async fn of(link: &str, headers: &HashMap<String, String>) -> Vec<Chapter> {
    if !(link.starts_with("http://") || link.starts_with("https://")) {
        return Vec::new();
    }
    let from = env::hidden(link);
    let headers = headers
        .iter()
        .filter_map(|(name, value)| Some((header::HeaderName::from_bytes(name.as_bytes()).ok()?, header::HeaderValue::from_str(value).ok()?)))
        .filter(|(name, _)| *name != header::RANGE)
        .collect();
    let web = Web { link: link.to_owned(), headers, until: Instant::now() + PATIENCE, left: BUDGET, tried_again: false };
    let runtime = tokio::runtime::Handle::current();
    let done = tokio::task::spawn_blocking(move || {
        let web = RefCell::new(web);
        let found = read_chapters(&|at, len| runtime.block_on(web.borrow_mut().read(at, len)));
        let read = BUDGET - web.borrow().left;
        (found, read)
    })
    .await;
    match done {
        Ok((Ok(found), read)) => {
            tracing::info!(from, chapters = found.len(), read, "a film's chapters are read");
            found
        }
        Ok((Err(why), read)) => {
            tracing::info!(from, why, read, "a film's chapters couldn't be read");
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(file: Vec<u8>) -> impl Fn(u64, u64) -> Result<Vec<u8>, String> {
        move |from, length| {
            let from = (from as usize).min(file.len());
            Ok(file[from..file.len().min(from.saturating_add(length as usize))].to_vec())
        }
    }

    fn found(file: Vec<u8>) -> Vec<(u64, String)> {
        read_chapters(&reader(file)).unwrap().into_iter().map(|one| (one.at, one.name)).collect()
    }

    fn said(rows: &[(u64, &str)]) -> Vec<(u64, String)> {
        rows.iter().map(|(at, name)| (*at, (*name).to_owned())).collect()
    }

    fn element(id: u32, data: &[u8]) -> Vec<u8> {
        let mut out: Vec<u8> = id.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
        // (A size of four bytes, always.)
        out.extend((data.len() as u32 | 0x1000_0000).to_be_bytes());
        out.extend_from_slice(data);
        out
    }

    fn number(id: u32, value: u64) -> Vec<u8> {
        element(id, &value.to_be_bytes())
    }

    fn atom(seconds: u64, names: &[(&str, &str)], more: &[u8]) -> Vec<u8> {
        let mut inside = number(0x91, seconds * 1_000_000_000);
        for (language, name) in names {
            let mut shown = element(0x85, name.as_bytes());
            if !language.is_empty() {
                shown.extend(element(0x437C, language.as_bytes()));
            }
            inside.extend(element(0x80, &shown));
        }
        inside.extend_from_slice(more);
        element(0xB6, &inside)
    }

    /// Start, list of what is where, something large, one cluster and then the chapters.
    fn mkv(editions: &[Vec<u8>], listed: bool) -> Vec<u8> {
        let chapters = element(CHAPTERS, &editions.concat());
        let filler = element(0xEC, &vec![0; 100_000]);
        let cluster = element(CLUSTER, &[0; 500]);
        let seek = |place: u64| element(SEEK_HEAD, &element(0x4DBB, &[element(0x53AB, &CHAPTERS.to_be_bytes()), number(0x53AC, place)].concat()));
        let before = filler.len() + if listed { seek(0).len() + cluster.len() } else { 0 };
        let inside = if listed {
            [seek(before as u64), filler, cluster, chapters].concat()
        } else {
            [filler, chapters, cluster].concat()
        };
        let mut file = element(0x1A45_DFA3, &element(0x4282, b"matroska"));
        file.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        file.extend(inside);
        file
    }

    #[test]
    fn matroskas_chapters_are_found_and_read() {
        let hidden = number(0x98, 1);
        let inner = atom(30, &[("eng", "Opening")], &[]);
        let edition = element(0x45B9, &[
            atom(600, &[("dan", "Slut"), ("eng", "End Credits")], &[]),
            atom(0, &[("", "Chapter 01")], &inner),
            atom(100, &[("jpn", "Honpen")], &[]),
            atom(200, &[("eng", "00:03:20.000")], &[]),
            atom(300, &[("eng", "Secret")], &hidden),
            atom(400, &[], &number(0x4598, 0)),
        ]
        .concat());
        let other = element(0x45B9, &[atom(0, &[("eng", "No")], &[]), atom(900, &[("eng", "No")], &[])].concat());
        let chosen = element(0x45B9, &[number(0x45DB, 1), edition[6..].to_vec()].concat());
        let want = said(&[(0, "Chapter 1"), (30_000, "Opening"), (100_000, "Honpen"), (200_000, "Chapter 4"), (600_000, "End Credits")]);
        assert_eq!(found(mkv(std::slice::from_ref(&edition), true)), want);
        assert_eq!(found(mkv(std::slice::from_ref(&edition), false)), want);
        assert_eq!(found(mkv(&[other.clone(), chosen], true)), want);
        let secret = element(0x45B9, &[number(0x45BD, 1), other[6..].to_vec()].concat());
        assert_eq!(found(mkv(&[secret, edition], true)), want);
        assert!(found(mkv(&[], true)).is_empty());
    }

    #[test]
    fn chapters_that_are_no_help_are_none() {
        let edition = |times: &[u64]| element(0x45B9, &times.iter().map(|at| atom(*at, &[("eng", "A")], &[])).collect::<Vec<_>>().concat());
        assert!(found(mkv(&[edition(&[90])], true)).is_empty());
        assert!(found(mkv(&[edition(&[0, 20, 59])], true)).is_empty());
        assert_eq!(found(mkv(&[edition(&[0, 60])], true)).len(), 2);
        assert!(read_chapters(&reader(b"<html>no film here</html>".to_vec())).is_err());
        let whole = mkv(&[edition(&[0, 60])], true);
        for end in [0, 3, 20, 40, whole.len() - 3] {
            let _ = read_chapters(&reader(whole[..end].to_vec()));
        }
    }

    fn boxed(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32 + 8).to_be_bytes(), name.as_slice(), data].concat()
    }

    fn numbers(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_be_bytes()).collect()
    }

    fn film(mdat: &[u8], moov: &[u8]) -> Vec<u8> {
        [boxed(b"ftyp", b"isom"), boxed(b"mdat", mdat), boxed(b"moov", moov)].concat()
    }

    #[test]
    fn mp4s_own_list_is_read() {
        let mut chpl = vec![1, 0, 0, 0, 0, 0, 0, 0, 2];
        for (seconds, name) in [(0u64, "Intro"), (95, "Chapter 2")] {
            chpl.extend((seconds * 10_000_000).to_be_bytes());
            chpl.push(name.len() as u8);
            chpl.extend(name.as_bytes());
        }
        let moov = [boxed(b"trak", &[0; 40_000]), boxed(b"udta", &boxed(b"chpl", &chpl))].concat();
        assert_eq!(found(film(&[0; 200_000], &moov)), said(&[(0, "Intro"), (95_000, "Chapter 2")]));
    }

    #[test]
    fn mp4s_chapter_track_is_read() {
        let sample = |name: &str| [&(name.len() as u16).to_be_bytes(), name.as_bytes()].concat();
        let samples = [sample("Recap"), sample("The film"), sample("")];
        let mdat = samples.concat();
        // (The samples begin after `ftyp` and the head of `mdat`.)
        let first = 20;
        let second = first + samples[0].len() as u32;
        let table = [
            boxed(b"stts", &numbers(&[0, 2, 1, 70_000, 2, 30_000])),
            boxed(b"stsc", &numbers(&[0, 2, 1, 1, 1, 2, 2, 1])),
            boxed(b"stsz", &numbers(&[0, 0, 3, samples[0].len() as u32, samples[1].len() as u32, samples[2].len() as u32])),
            boxed(b"stco", &numbers(&[0, 2, first, second])),
        ]
        .concat();
        let media = [boxed(b"mdhd", &numbers(&[0, 0, 0, 1000, 130_000])), boxed(b"minf", &boxed(b"stbl", &table))].concat();
        let head = |number: u32| boxed(b"tkhd", &numbers(&[0, 0, 0, number]));
        let video = [head(1), boxed(b"tref", &boxed(b"chap", &numbers(&[2])))].concat();
        let names = [head(2), boxed(b"mdia", &media)].concat();
        let moov = [boxed(b"trak", &video), boxed(b"trak", &names)].concat();
        assert_eq!(found(film(&mdat, &moov)), said(&[(0, "Recap"), (70_000, "The film"), (100_000, "Chapter 3")]));
    }

    #[test]
    fn names_say_what_they_are() {
        for (name, what) in [("Opening Theme", Some("intro")), ("INTRO", Some("intro")), ("Previously on", Some("recap")), ("Intro / Recap", Some("recap"))] {
            assert_eq!(kind(name), what, "{name}");
        }
        for (name, what) in [("Outro", Some("credits")), ("End Credits", Some("credits")), ("Ending", Some("credits")), ("Preview", None), ("Chapter 3", None)] {
            assert_eq!(kind(name), what, "{name}");
        }
        for name in ["", "Chapter 01", "chapter #7", "00:12:31.000", "12"] {
            assert!(says_nothing(name), "{name}");
        }
        assert!(!says_nothing("Chapter One") && !says_nothing("Part 1"));
    }

    /// A server that answers every question the same way, and notes what was asked.
    async fn server(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let link = format!("http://{}/film?key=secret", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let noted = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut there, _)) = listener.accept().await {
                let mut bytes = vec![0; 4096];
                let read = there.read(&mut bytes).await.unwrap_or(0);
                let question = String::from_utf8_lossy(&bytes[..read]).to_lowercase();
                let reply = answer(&question);
                noted.lock().unwrap().push(question);
                let _ = there.write_all(&reply).await;
            }
        });
        (link, asked)
    }

    #[tokio::test]
    async fn only_parts_are_taken_from_the_web() {
        let file = mkv(&[element(0x45B9, &[atom(0, &[("eng", "A")], &[]), atom(90, &[("eng", "B")], &[])].concat())], true);
        let (link, asked) = server(move |question| {
            let range = question.split("range: bytes=").nth(1).and_then(|rest| rest.split_whitespace().next()).unwrap();
            let (from, to) = range.split_once('-').unwrap();
            let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
            let part = &file[from.min(file.len())..(to + 1).min(file.len())];
            let head = format!("HTTP/1.1 206 x\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{to}/{}\r\nConnection: close\r\n\r\n", part.len(), file.len());
            [head.into_bytes(), part.to_vec()].concat()
        })
        .await;
        let headers = HashMap::from([("X-Mine".to_owned(), "yes".to_owned()), ("Range".to_owned(), "bytes=0-".to_owned())]);
        assert_eq!(of(&link, &headers).await.len(), 2);
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert!(asked.iter().all(|question| question.contains("x-mine: yes") && question.matches("range:").count() == 1));
    }

    #[tokio::test]
    async fn a_whole_film_is_not_taken_and_a_lost_answer_is_asked_again() {
        let (link, asked) = server(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 9000000000\r\n\r\n".to_vec()).await;
        assert!(of(&link, &HashMap::new()).await.is_empty());
        assert_eq!(asked.lock().unwrap().len(), 1);
        let (link, asked) = server(|_| Vec::new()).await;
        assert!(of(&link, &HashMap::new()).await.is_empty());
        assert_eq!(asked.lock().unwrap().len(), 2);
        assert!(of("magnet:?x", &HashMap::new()).await.is_empty());
    }
}
