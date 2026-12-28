//! Subtitles from add-ons: SubRip and WebVTT, drawn by us.

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: u64,
    pub to: u64,
    pub words: String,
}

pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            // (Old files are in Western Europe's letters, where each byte is one.)
            std::str::from_utf8(bytes)
                .map(str::to_owned)
                .unwrap_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect())
        }
    }
}

fn wide(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|two| read([two[0], two[1]])).collect();
    String::from_utf16_lossy(&units)
}

pub fn parse(text: &str) -> Vec<Cue> {
    let mut cues: Vec<Cue> = Vec::new();
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        let Some((from, to)) = line.split_once("-->") else { continue };
        let (Some(from), Some(to)) = (time(from), time(to)) else { continue };
        let mut words = Vec::new();
        while let Some(line) = lines.next_if(|line| !line.is_empty() && !line.contains("-->")) {
            words.push(plain(line));
        }
        // (The next one's number, when no empty line comes before it.)
        if lines.peek().is_some_and(|line| line.contains("-->"))
            && words.last().is_some_and(|last| last.chars().all(|c| c.is_ascii_digit()))
        {
            words.pop();
        }
        let words = words.join("\n").trim().to_owned();
        if !words.is_empty() && to > from {
            cues.push(Cue { from, to, words });
        }
    }
    cues.sort_by_key(|cue| cue.from);
    cues
}

pub fn at(cues: &[Cue], ms: u64) -> String {
    let end = cues.partition_point(|cue| cue.from <= ms);
    let now: Vec<&str> = cues[end.saturating_sub(4)..end]
        .iter()
        .filter(|cue| cue.to > ms)
        .map(|cue| cue.words.as_str())
        .collect();
    now.join("\n")
}

/// When something else is said (or nothing any more), after `ms`.
pub fn next_change(cues: &[Cue], ms: u64) -> Option<u64> {
    let end = cues.partition_point(|cue| cue.from <= ms);
    let begins = cues.get(end).map(|cue| cue.from);
    let ends = cues[end.saturating_sub(4)..end].iter().map(|cue| cue.to).filter(|to| *to > ms).min();
    begins.into_iter().chain(ends).min()
}

fn time(text: &str) -> Option<u64> {
    let text = text.trim().split_whitespace().next()?.replace(',', ".");
    let mut seconds = 0.;
    for part in text.split(':') {
        seconds = seconds * 60. + part.parse::<f64>().ok()?;
    }
    (seconds >= 0.).then(|| (seconds * 1000.).round() as u64)
}

fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut inside = None;
    for c in line.chars() {
        match (inside, c) {
            (None, '<') => inside = Some('>'),
            (None, '{') => inside = Some('}'),
            (Some(end), c) if c == end => inside = None,
            (None, c) => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subrip_and_webvtt() {
        let cues = parse("1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Tidevandet</i>\r\ner æøå\r\n\r\n2\n00:00:02,000 --> 00:00:04,000\n{\\an8}Two\n3\n01:00:05,000 --> 01:00:06,000\nThree");
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].words, "Tidevandet\ner æøå");
        assert_eq!(cues[1].words, "Two");
        assert_eq!(cues[2].from, 3_605_000);
        assert_eq!(at(&cues, 2_200), "Tidevandet\ner æøå\nTwo");
        assert_eq!(at(&cues, 5_000), "");
        assert_eq!(next_change(&cues, 0), Some(1000));
        assert_eq!(next_change(&cues, 1_200), Some(2000));
        assert_eq!(next_change(&cues, 2_200), Some(2500));
        assert_eq!(next_change(&cues, 3_606_500), None);
        let cues = parse("WEBVTT\n\n00:01.000 --> 00:02.000 align:middle\nHej &amp; farvel\n");
        assert_eq!(cues, [Cue { from: 1000, to: 2000, words: "Hej & farvel".into() }]);
    }

    #[test]
    fn old_letters() {
        assert_eq!(decode(b"bl\xe5b\xe6r"), "blåbær");
        assert_eq!(decode("\u{feff}blåbær".as_bytes()), "blåbær");
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0, 0xE5, 0]), "aå");
    }
}
