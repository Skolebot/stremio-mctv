//! Where a film's whole pictures are, and one of them at a time.
//!
//! A film file has a list of its keyframes: pictures that need no other to be
//! drawn. With that list a picture for the timeline takes one small read, instead
//! of a second player that opens the film and goes looking. This reads the list of
//! Matroska/WebM and MP4 files and hands out single pictures as tiny Matroska
//! files, which any decoder opens at once.

use std::ops::Range;

/// Part of a file: from where, how much. Fewer bytes come back at its end.
pub(crate) type Read<'a> = dyn Fn(u64, u64) -> Result<Vec<u8>, String> + 'a;

const FIRST_READ: u64 = 256 * 1024;
/// More than this isn't a list of keyframes any more.
const LONGEST_LIST: u64 = 48 << 20;
const LARGEST_PICTURE: u64 = 24 << 20;
const MOST_BOXES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Spot {
    seconds: f64,
    /// Matroska: the cluster's place. MP4: the picture's own.
    at: u64,
    /// Matroska: how far into the cluster, if the file says. MP4: its size.
    extra: Option<u64>,
}

#[derive(Debug)]
pub(crate) struct Keyframes {
    pub duration: f64,
    spots: Vec<Spot>,
    /// Everything of the tiny file before its picture.
    head: Vec<u8>,
    track: u64,
    matroska: bool,
    /// When the lines of each of its own subtitles show, from and to in seconds.
    pub subtitles: Vec<Vec<(f64, f64)>>,
}

impl Keyframes {
    pub fn open(read: &Read) -> Result<Self, String> {
        let start = read(0, FIRST_READ)?;
        let found = if start.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
            matroska(read, &start)
        } else if start.get(4..8) == Some(b"ftyp") {
            mp4(read, &start)
        } else {
            Err("neither Matroska nor MP4".to_owned())
        }?;
        if found.spots.len() < 2 || !found.duration.is_finite() || found.duration <= 0.0 {
            return Err("no list of keyframes".to_owned());
        }
        Ok(found)
    }

    pub fn len(&self) -> usize {
        self.spots.len()
    }

    /// The last one at or before `seconds`.
    pub fn at(&self, seconds: f64) -> usize {
        self.spots
            .partition_point(|spot| spot.seconds <= seconds + 0.001)
            .saturating_sub(1)
    }

    pub fn seconds(&self, index: usize) -> f64 {
        self.spots[index].seconds
    }

    /// One picture as a file of its own. `guess` is about how large they are, and is told better.
    pub fn picture(&self, read: &Read, index: usize, guess: &mut u64) -> Result<Vec<u8>, String> {
        let spot = self.spots.get(index).ok_or("no such keyframe")?;
        let frame = if self.matroska {
            // (If that cluster's own head is longer or shorter than the first one's: from its start.)
            self.from_cluster(read, spot, *guess).or_else(|error| match spot.extra {
                Some(_) => self.from_cluster(read, &Spot { extra: None, ..spot.clone() }, *guess),
                None => Err(error),
            })?
        } else {
            let size = spot.extra.unwrap_or(0);
            if size == 0 || size > LARGEST_PICTURE {
                return Err("a picture without a size".to_owned());
            }
            let frame = read(spot.at, size)?;
            if (frame.len() as u64) < size {
                return Err("the file ends inside a picture".to_owned());
            }
            frame
        };
        // A little more than the last ones: seldom a second read, little for nothing.
        *guess = ((*guess * 3 + frame.len() as u64 * 5 / 4) / 4).clamp(64 * 1024, 2 << 20);
        let mut block = vec![0x81, 0, 0, 0x80];
        if self.matroska {
            block.splice(0..1, number(self.track));
        }
        block.extend_from_slice(&frame);
        let mut cluster = element(0xE7, &[0]);
        cluster.extend(element(0xA3, &block));
        let mut file = self.head.clone();
        file.extend(element(0x1F43_B675, &cluster));
        Ok(file)
    }

    fn from_cluster(&self, read: &Read, spot: &Spot, guess: u64) -> Result<Vec<u8>, String> {
        let start = spot.at + spot.extra.unwrap_or(0);
        let mut bytes = read(start, guess)?;
        // A relative place counts from inside the cluster, after its own name and size.
        let mut place = 0;
        if spot.extra.is_none() {
            place = head(&bytes, 0).filter(|e| e.id == 0x1F43_B675).ok_or("no cluster there")?.data;
        }
        loop {
            match first_picture(&bytes, place, self.track) {
                Found::There(range) => return Ok(bytes[range].to_vec()),
                Found::Longer(to) => {
                    let have = bytes.len() as u64;
                    let to = (to as u64).max(have + guess);
                    if to > LARGEST_PICTURE {
                        return Err("too large for a picture".to_owned());
                    }
                    let more = read(start + have, to - have)?;
                    if more.is_empty() {
                        return Err("the file ends inside a picture".to_owned());
                    }
                    bytes.extend(more);
                }
                Found::Nowhere => return Err("no keyframe there".to_owned()),
            }
        }
    }
}

enum Found {
    There(Range<usize>),
    /// Not to be told before so many bytes are here.
    Longer(usize),
    Nowhere,
}

/// The first keyframe of `track` among a cluster's parts from `place` on.
fn first_picture(bytes: &[u8], mut place: usize, track: u64) -> Found {
    loop {
        let Some(part) = head(bytes, place) else {
            return if bytes.len() < place + 12 { Found::Longer(place + 12) } else { Found::Nowhere };
        };
        let Some(size) = part.size else { return Found::Nowhere };
        let end = part.data + size as usize;
        match part.id {
            0xA3 | 0xA0 => {
                if bytes.len() < end.min(part.data + 32) {
                    return Found::Longer(end);
                }
                // A group holds its block and what else is known of it: a reference to another
                // picture means that this one isn't whole by itself.
                let (block, whole) = if part.id == 0xA3 {
                    (Some(part.data..end), None)
                } else {
                    let mut block = None;
                    let mut whole = true;
                    let mut inside = part.data;
                    while inside < end {
                        if bytes.len() < inside + 12 && bytes.len() < end {
                            return Found::Longer(end);
                        }
                        let Some(inner) = head(bytes, inside) else { break };
                        let Some(size) = inner.size else { break };
                        let to = inner.data + size as usize;
                        match inner.id {
                            0xA1 => block = Some(inner.data..to),
                            0xFB => whole = false,
                            _ => {}
                        }
                        inside = to;
                    }
                    (block, Some(whole))
                };
                if let Some(block) = block
                    && let Some((number, length)) = vint(bytes, block.start, true)
                    && number == Some(track)
                {
                    let Some(&flags) = bytes.get(block.start + length + 2) else {
                        return Found::Longer(block.end);
                    };
                    if whole.unwrap_or(flags & 0x80 != 0) {
                        if flags & 0x06 != 0 {
                            return Found::Nowhere;
                        }
                        let data = block.start + length + 3..block.end;
                        return if bytes.len() < data.end || data.is_empty() {
                            Found::Longer(data.end)
                        } else {
                            Found::There(data)
                        };
                    }
                }
            }
            // The next cluster: this one had none.
            0x1F43_B675 | 0x1C53_BB6B => return Found::Nowhere,
            _ => {}
        }
        place = end;
    }
}

struct Head {
    id: u32,
    /// None: it doesn't say (a live recording).
    size: Option<u64>,
    data: usize,
}

/// A number that says its own length in its first bits. (None: "unknown".)
fn vint(bytes: &[u8], at: usize, strip: bool) -> Option<(Option<u64>, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let raw = bytes.get(at..at + length)?;
    let mut value = raw.iter().fold(0u64, |sum, &b| sum << 8 | u64::from(b));
    if strip {
        let mask = (1u64 << (7 * length)) - 1;
        value &= mask;
        if value == mask {
            return Some((None, length));
        }
    }
    Some((Some(value), length))
}

fn head(bytes: &[u8], at: usize) -> Option<Head> {
    let (id, a) = vint(bytes, at, false)?;
    let (size, b) = vint(bytes, at + a, true)?;
    // (Nothing is larger than a film: a broken file mustn't overflow the sums.)
    if size.is_some_and(|size| size > 1 << 46) {
        return None;
    }
    Some(Head { id: u32::try_from(id?).ok()?, size, data: at + a + b })
}

fn number(value: u64) -> Vec<u8> {
    let length = (1..8).find(|n| value < (1 << (7 * n)) - 1).unwrap_or(8);
    (value | 1 << (7 * length)).to_be_bytes()[8 - length..].to_vec()
}

fn element(id: u32, data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = id.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
    out.extend(number(data.len() as u64));
    out.extend_from_slice(data);
    out
}

fn uint(data: &[u8]) -> u64 {
    data.iter().take(8).fold(0, |sum, &b| sum << 8 | u64::from(b))
}

fn float(data: &[u8]) -> f64 {
    match data.len() {
        4 => f64::from(f32::from_be_bytes(data.try_into().unwrap())),
        8 => f64::from_be_bytes(data.try_into().unwrap()),
        _ => 0.0,
    }
}

/// The parts of a piece that is here whole.
fn parts(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let part = head(data, at)?;
        let end = part.data + part.size? as usize;
        at = end;
        Some((part.id, data.get(part.data..end)?))
    })
}

/// What of the tiny file comes before its picture, around the picture's `track`.
fn tiny(track: &[u8]) -> Vec<u8> {
    let mut header = Vec::new();
    for (id, value) in [(0x4286, 1), (0x42F7, 1), (0x42F2, 4), (0x42F3, 8)] {
        header.extend(element(id, &[value]));
    }
    header.extend(element(0x4282, b"matroska"));
    header.extend(element(0x4287, &[4]));
    header.extend(element(0x4285, &[2]));
    let mut out = element(0x1A45_DFA3, &header);
    // The segment doesn't say how long it is.
    out.extend([0x18, 0x53, 0x80, 0x67, 0xFF]);
    out.extend(element(0x1549_A966, &element(0x2A_D7B1, &1_000_000u32.to_be_bytes())));
    out.extend(element(0x1654_AE6B, &element(0xAE, track)));
    out
}

fn matroska(read: &Read, start: &[u8]) -> Result<Keyframes, String> {
    let first = head(start, 0).ok_or("a broken start")?;
    let segment = head(start, first.data + first.size.ok_or("a broken start")? as usize)
        .filter(|part| part.id == 0x1853_8067)
        .ok_or("no segment")?;
    let base = segment.data as u64;
    // A whole part, from what is here already or read for it.
    let whole = |at: u64, id: u32| -> Result<Vec<u8>, String> {
        let here = start.get(at as usize..).filter(|rest| rest.len() > 12);
        let mut bytes = match here {
            Some(rest) => rest.to_vec(),
            None => read(at, FIRST_READ)?,
        };
        let part = head(&bytes, 0).filter(|part| part.id == id).ok_or("a part isn't where it should be")?;
        let end = part.data as u64 + part.size.ok_or("a part without a size")?;
        if end > LONGEST_LIST {
            return Err("a part is too long".to_owned());
        }
        if (bytes.len() as u64) < end {
            let have = bytes.len() as u64;
            bytes.extend(read(at + have, end - have)?);
        }
        bytes.get(part.data..end as usize).map(<[u8]>::to_vec).ok_or_else(|| "a part is cut off".to_owned())
    };
    let (mut info, mut tracks, mut cues) = (None, None, None);
    let mut place = segment.data;
    while let Some(part) = head(start, place) {
        match part.id {
            0x114D_9B74 => {
                let Some(list) = part.size.and_then(|size| start.get(part.data..part.data + size as usize))
                else {
                    break;
                };
                for (_, seek) in parts(list).filter(|(id, _)| *id == 0x4DBB) {
                    let mut what = 0;
                    let mut at = None;
                    for (id, data) in parts(seek) {
                        match id {
                            0x53AB => what = uint(data),
                            0x53AC => at = Some(base + uint(data)),
                            _ => {}
                        }
                    }
                    match what {
                        0x1549_A966 => info = info.or(at),
                        0x1654_AE6B => tracks = tracks.or(at),
                        0x1C53_BB6B => cues = cues.or(at),
                        _ => {}
                    }
                }
            }
            0x1549_A966 => info = Some(place as u64),
            0x1654_AE6B => tracks = Some(place as u64),
            0x1C53_BB6B => cues = Some(place as u64),
            0x1F43_B675 => break,
            _ => {}
        }
        let Some(size) = part.size else { break };
        place = part.data + size as usize;
    }

    let info = whole(info.ok_or("nothing about the film")?, 0x1549_A966)?;
    let (mut scale, mut length) = (1_000_000, 0.0);
    for (id, data) in parts(&info) {
        match id {
            0x2A_D7B1 => scale = uint(data),
            0x4489 => length = float(data),
            _ => {}
        }
    }
    let unit = scale as f64 / 1e9;
    let tracks = whole(tracks.ok_or("no tracks")?, 0x1654_AE6B)?;
    let (track, entry) = parts(&tracks)
        .filter(|(id, _)| *id == 0xAE)
        .find_map(|(_, entry)| {
            let of = |wanted| parts(entry).find(|(id, _)| *id == wanted).map(|(_, data)| uint(data));
            (of(0x83) == Some(1)).then(|| of(0xD7).map(|number| (number, entry)))?
        })
        .ok_or("no video")?;
    let cues = whole(cues.ok_or("no list of keyframes")?, 0x1C53_BB6B)?;
    let written: Vec<u64> = parts(&tracks)
        .filter(|(id, _)| *id == 0xAE)
        .filter_map(|(_, entry)| {
            let of = |wanted| parts(entry).find(|(id, _)| *id == wanted).map(|(_, data)| uint(data));
            (of(0x83) == Some(0x11)).then(|| of(0xD7))?
        })
        .collect();
    let mut subtitles = vec![Vec::new(); written.len()];
    let mut spots = Vec::new();
    for (_, point) in parts(&cues).filter(|(id, _)| *id == 0xBB) {
        let mut seconds = 0.0;
        for (id, data) in parts(point) {
            match id {
                0xB3 => seconds = uint(data) as f64 * unit,
                0xB7 => {
                    let of = |wanted| parts(data).find(|(id, _)| *id == wanted).map(|(_, data)| uint(data));
                    if let Some(which) = written.iter().position(|number| of(0xF7) == Some(*number)) {
                        // (Pictures for subtitles don't say how long: until the next one, but not for ever.)
                        let long = of(0xB2).map_or(0.0, |long| long as f64 * unit);
                        subtitles[which].push((seconds, seconds + long));
                    }
                    if of(0xF7) == Some(track)
                        && let Some(cluster) = of(0xF1)
                    {
                        spots.push(Spot { seconds, at: base + cluster, extra: of(0xF0) });
                    }
                }
                _ => {}
            }
        }
    }
    spots.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    spots.dedup_by(|a, b| a.seconds == b.seconds);
    // A place inside a cluster counts from after its name and size: how long those are is the
    // same for nearly every cluster of a file, but only a look tells.
    if let Some(some) = spots.iter().find(|spot| spot.extra.is_some()) {
        let bytes = read(some.at, 16)?;
        let own = head(&bytes, 0).filter(|part| part.id == 0x1F43_B675).ok_or("no cluster there")?.data as u64;
        for spot in &mut spots {
            spot.extra = spot.extra.map(|inside| inside + own);
        }
    }
    Ok(Keyframes { duration: length * unit, spots, head: tiny(entry), track, matroska: true, subtitles: paired(subtitles) })
}

/// Lines without a length come from pictures, which have an entry for showing and one for clearing.
fn paired(mut subtitles: Vec<Vec<(f64, f64)>>) -> Vec<Vec<(f64, f64)>> {
    for lines in &mut subtitles {
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.dedup_by(|a, b| a.0 == b.0);
        if !lines.is_empty() && lines.iter().all(|line| line.1 <= line.0) {
            *lines = lines
                .chunks(2)
                .filter_map(|pair| Some((pair[0].0, pair.get(1)?.0)))
                .filter(|(from, to)| to - from < 12.0)
                .collect();
        }
    }
    subtitles.retain(|lines| !lines.is_empty());
    subtitles
}

/// The boxes of an MP4 piece that is here whole.
fn boxes(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (name, size, own) = box_head(data.get(at..)?)?;
        let size = if size == 0 { (data.len() - at) as u64 } else { size };
        let from = at + own;
        let to = at.checked_add(usize::try_from(size).ok()?)?;
        let inside = data.get(from..to)?;
        at = to;
        Some((name, inside))
    })
}

fn box_head(data: &[u8]) -> Option<(&[u8], u64, usize)> {
    let size = be32(data, 0)?;
    let name = data.get(4..8)?;
    if size == 1 {
        let large = u64::from(be32(data, 8)?) << 32 | u64::from(be32(data, 12)?);
        return (large >= 16).then_some((name, large, 16));
    }
    (size == 0 || size >= 8).then_some((name, u64::from(size), 8))
}

fn inside<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, name| {
        boxes(data).find(|(found, _)| *found == name.as_slice()).map(|(_, inside)| inside)
    })
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

/// A table of numbers after its version, flags and length; `wide` numbers a row.
fn table(data: Option<&[u8]>, wide: usize) -> Vec<&[u8]> {
    let Some(data) = data else { return Vec::new() };
    let count = be32(data, 4).unwrap_or(0) as usize;
    data.get(8..).unwrap_or_default().chunks_exact(wide * 4).take(count).collect()
}

fn mp4(read: &Read, start: &[u8]) -> Result<Keyframes, String> {
    let mut at = 0u64;
    let mut moov = None;
    for _ in 0..MOST_BOXES {
        let bytes = match start.get(at as usize..).filter(|rest| rest.len() >= 16) {
            Some(rest) => rest.to_vec(),
            None => read(at, FIRST_READ)?,
        };
        let Some((name, size, own)) = box_head(&bytes) else { break };
        if name == b"moov" {
            if size > LONGEST_LIST || size == 0 {
                return Err("the film's list is too long".to_owned());
            }
            let mut bytes = bytes.clone();
            if (bytes.len() as u64) < size {
                let have = bytes.len() as u64;
                bytes.extend(read(at + have, size - have)?);
            }
            moov = bytes.get(own..size as usize).map(<[u8]>::to_vec);
            break;
        }
        if size == 0 {
            break;
        }
        at = at.checked_add(size).ok_or("a broken box")?;
    }
    let moov = moov.ok_or("no list in the film")?;
    let media = boxes(&moov)
        .filter(|(name, _)| *name == b"trak")
        .filter_map(|(_, track)| inside(track, &[b"mdia"]))
        .find(|media| inside(media, &[b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide"))
        .ok_or("no video")?;
    let header = inside(media, &[b"mdhd"]).ok_or("no clock")?;
    let (scale, length) = if header.first() == Some(&1) {
        let high = be32(header, 24).ok_or("no clock")?;
        (be32(header, 20), u64::from(high) << 32 | u64::from(be32(header, 28).ok_or("no clock")?))
    } else {
        (be32(header, 12), u64::from(be32(header, 16).ok_or("no clock")?))
    };
    let scale = f64::from(scale.filter(|scale| *scale > 0).ok_or("no clock")?);
    let samples = inside(media, &[b"minf", b"stbl"]).ok_or("no samples")?;

    let kinds = inside(samples, &[b"stsd"]).and_then(|kinds| kinds.get(8..)).ok_or("no codec")?;
    let (name, kind) = boxes(kinds).next().ok_or("no codec")?;
    let (codec, own): (&[u8], &[u8; 4]) = match name {
        b"avc1" => (b"V_MPEG4/ISO/AVC", b"avcC"),
        b"hvc1" | b"hev1" => (b"V_MPEGH/ISO/HEVC", b"hvcC"),
        b"av01" => (b"V_AV1", b"av1C"),
        _ => return Err("a codec for the other way".to_owned()),
    };
    let more = kind.get(78..).ok_or("no codec")?;
    let private = inside(more, &[own]).ok_or("no codec")?;
    let (width, height) = (be16(kind, 24).ok_or("no size")?, be16(kind, 26).ok_or("no size")?);

    // Which samples are whole pictures; without a list, all are.
    let syncs: Vec<u32> = table(inside(samples, &[b"stss"]), 1).iter().filter_map(|row| be32(row, 0)).collect();
    if syncs.is_empty() {
        return Err("no list of keyframes".to_owned());
    }
    let sizes = inside(samples, &[b"stsz"]).ok_or("no sizes")?;
    let same = be32(sizes, 4).unwrap_or(0);
    let size = |sample: usize| if same > 0 { Some(same) } else { be32(sizes, 12 + sample * 4) };
    let chunks: Vec<u64> = match inside(samples, &[b"stco"]) {
        Some(places) => table(Some(places), 1).iter().filter_map(|row| be32(row, 0)).map(u64::from).collect(),
        None => table(inside(samples, &[b"co64"]), 2)
            .iter()
            .filter_map(|row| Some(u64::from(be32(row, 0)?) << 32 | u64::from(be32(row, 4)?)))
            .collect(),
    };
    let runs: Vec<(u32, u32)> = table(inside(samples, &[b"stsc"]), 3)
        .iter()
        .filter_map(|row| Some((be32(row, 0)?, be32(row, 4)?)))
        .collect();
    let steps: Vec<(u32, u32)> = table(inside(samples, &[b"stts"]), 2)
        .iter()
        .filter_map(|row| Some((be32(row, 0)?, be32(row, 4)?)))
        .collect();

    // One walk through the chunks and one through the clock, with the keyframes in order.
    let mut spots = Vec::with_capacity(syncs.len());
    let (mut run, mut chunk, mut first) = (0, 0usize, 0u64);
    let (mut step, mut before, mut clock) = (0, 0u64, 0u64);
    'all: for sync in syncs {
        let sample = u64::from(sync.saturating_sub(1));
        let place = loop {
            while runs.get(run + 1).is_some_and(|next| next.0 as usize <= chunk + 1) {
                run += 1;
            }
            let (Some(&start), Some(&(_, count))) = (chunks.get(chunk), runs.get(run)) else { break 'all };
            if sample < first + u64::from(count) {
                let mut place = start;
                for earlier in first..sample {
                    place += u64::from(size(earlier as usize).unwrap_or(0));
                }
                break place;
            }
            first += u64::from(count);
            chunk += 1;
        };
        while let Some(&(count, long)) = steps.get(step)
            && sample >= before + u64::from(count)
        {
            before += u64::from(count);
            clock += u64::from(count) * u64::from(long);
            step += 1;
        }
        let long = steps.get(step).map_or(0, |step| u64::from(step.1));
        let seconds = (clock + (sample - before) * long) as f64 / scale;
        let Some(size) = size(sample as usize) else { break };
        spots.push(Spot { seconds, at: place, extra: Some(u64::from(size)) });
    }

    let mut entry = Vec::new();
    for id in [0xD7, 0x73C5, 0x83] {
        entry.extend(element(id, &[1]));
    }
    entry.extend(element(0x86, codec));
    entry.extend(element(0x63A2, private));
    let mut video = element(0xB0, &width.to_be_bytes());
    video.extend(element(0xBA, &height.to_be_bytes()));
    entry.extend(element(0xE0, &video));
    Ok(Keyframes { duration: length as f64 / scale, spots, head: tiny(&entry), track: 1, matroska: false, subtitles: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_back_as_they_went() {
        for value in [0, 1, 126, 127, 128, 16_382, 16_383, 1 << 20, 5_000_000_000] {
            let bytes = number(value);
            assert_eq!(vint(&bytes, 0, true), Some((Some(value), bytes.len())));
        }
        assert_eq!(vint(&[0xFF], 0, true), Some((None, 1)));
        assert_eq!(vint(&[0], 0, true), None);
        assert_eq!(vint(&[0x40], 0, true), None);
    }

    fn reader(file: Vec<u8>) -> impl Fn(u64, u64) -> Result<Vec<u8>, String> {
        move |from, length| {
            let from = (from as usize).min(file.len());
            Ok(file[from..(from + length as usize).min(file.len())].to_vec())
        }
    }

    /// A film with a picture at 0, 5 and 10 seconds; the one at 5 has sound in front of it, and
    /// the one at 10 lies in a group.
    fn film(relative: bool) -> Vec<u8> {
        let mut track = element(0xD7, &[2]);
        track.extend(element(0x83, &[1]));
        track.extend(element(0x86, b"V_MPEG4/ISO/AVC"));
        let mut info = element(0x2A_D7B1, &1_000_000u32.to_be_bytes());
        info.extend(element(0x4489, &15_000f64.to_be_bytes()));
        let cluster = |parts: Vec<Vec<u8>>| element(0x1F43_B675, &parts.concat());
        let picture = |fill: u8, size: usize| [vec![0x82, 0, 0, 0x80], vec![fill; size]].concat();
        let sound = element(0xA3, &[vec![0x81, 0, 0, 0x80], vec![9; 40]].concat());
        let clusters = [
            cluster(vec![element(0xE7, &[0]), element(0xA3, &picture(1, 300))]),
            cluster(vec![element(0xE7, &[0x13, 0x88]), sound, element(0xA3, &picture(2, 200_000))]),
            cluster(vec![element(0xE7, &[0x27, 0x10]), element(0xA0, &element(0xA1, &picture(3, 500)))]),
        ];
        let mut body = element(0x1549_A966, &info);
        body.extend(element(0x1654_AE6B, &element(0xAE, &track)));
        let mut cues = Vec::new();
        let seek = 40;
        let mut at = seek + body.len();
        for (index, cluster) in clusters.iter().enumerate() {
            let mut place = element(0xF7, &[2]);
            place.extend(element(0xF1, &(at as u32).to_be_bytes()));
            if relative && index == 1 {
                place.extend(element(0xF0, &[4 + 2 + 44]));
            }
            let mut point = element(0xB3, &(index as u32 * 5000).to_be_bytes());
            point.extend(element(0xB7, &place));
            cues.extend(element(0xBB, &point));
            at += cluster.len();
        }
        let mut list = element(0x53AB, &0x1C53_BB6Bu32.to_be_bytes());
        list.extend(element(0x53AC, &(at as u32).to_be_bytes()));
        let mut lead = element(0x114D_9B74, &element(0x4DBB, &list));
        let fill = seek - lead.len() - 2;
        lead.extend(element(0xEC, &vec![0; fill]));
        assert_eq!(lead.len(), seek);
        let mut out = element(0x1A45_DFA3, &element(0x4282, b"matroska"));
        out.extend([0x18, 0x53, 0x80, 0x67, 0xFF]);
        out.extend(lead);
        out.extend(body);
        out.extend(clusters.concat());
        out.extend(element(0x1C53_BB6B, &cues));
        out
    }

    #[test]
    fn a_matroska_films_pictures_are_found() {
        for relative in [false, true] {
            let read = reader(film(relative));
            let film = Keyframes::open(&read).unwrap();
            assert_eq!((film.len(), film.duration), (3, 15.0));
            assert_eq!([0.0, 4.9, 5.0, 9.0, 99.0].map(|s| film.at(s)), [0, 0, 1, 1, 2]);
            for (index, size) in [(0, 300), (1, 200_000), (2, 500)] {
                let mut guess = 1000;
                let file = film.picture(&read, index, &mut guess).unwrap();
                assert!(file.ends_with(&vec![index as u8 + 1; size]), "{relative} {index}");
                assert!(file.len() < size + 300);
            }
        }
    }

    #[test]
    fn broken_files_end_with_a_word_not_a_crash() {
        let whole = film(true);
        for cut in (0..whole.len()).step_by(997).chain(0..200) {
            let read = reader(whole[..cut].to_vec());
            if let Ok(film) = Keyframes::open(&read) {
                let _ = film.picture(&read, 1, &mut 1000);
            }
        }
        let mut seed = 7u32;
        for _ in 0..4000 {
            let mut bad = whole[..600].to_vec();
            bad.extend(&whole[whole.len() - 200..]);
            for _ in 0..4 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = seed as usize / 7 % bad.len();
                bad[at] = (seed >> 16) as u8;
            }
            let read = reader(bad);
            if let Ok(film) = Keyframes::open(&read) {
                let _ = film.picture(&read, 0, &mut 1000);
            }
        }
    }

    /// `FILMS="a.mkv b.mp4" cargo test real_films -- --nocapture`: writes the tiny files beside.
    #[test]
    fn real_films() {
        let Ok(films) = std::env::var("FILMS") else { return };
        for path in films.split_whitespace() {
            let file = std::fs::read(path).unwrap();
            let reads = std::cell::RefCell::new((0, 0));
            let read = |from: u64, length: u64| {
                let from = (from as usize).min(file.len());
                let part = file[from..(from + length as usize).min(file.len())].to_vec();
                let mut reads = reads.borrow_mut();
                *reads = (reads.0 + 1, reads.1 + part.len());
                Ok(part)
            };
            let film = Keyframes::open(&read).unwrap();
            println!("{path}: {} keyframes, {:.1} s, opened with {:?}", film.len(), film.duration, reads.borrow());
            let mut guess = 256 * 1024;
            for part in [0.0, 0.33, 0.66, 0.95] {
                let index = film.at(film.duration * part);
                *reads.borrow_mut() = (0, 0);
                let tiny = film.picture(&read, index, &mut guess).unwrap();
                println!("  {:.2} s: {} bytes, read {:?}", film.seconds(index), tiny.len(), reads.borrow());
                std::fs::write(format!("{path}.{:.0}.tiny.mkv", part * 100.0), tiny).unwrap();
            }
        }
    }
}
