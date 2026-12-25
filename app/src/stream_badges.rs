//! What a source is, read from the text its add-on wrote about it.
//!
//! Add-ons only send a name and a description, laid out however the person set
//! their formatter up. The marks of one such formatter (▣ ✦ ♬ ♯ ◈ ⇄ ⛉ ✓ ») are
//! followed where they are; anything missing is looked for in the words
//! themselves and in the file's name.

/// How soon a source can play.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum State {
    #[default]
    Unknown = 0,
    Ready = 1,
    Waiting = 2,
    Peers = 3,
    Usenet = 4,
    Web = 5,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub state: State,
    /// The add-on it's from, when its words say so.
    pub from: String,
    pub resolution: String,
    pub quality: String,
    /// Out of five; `None` when it wasn't rated.
    pub stars: Option<u8>,
    pub badges: Vec<String>,
    /// Size, bitrate, languages, who made it.
    pub facts: Vec<String>,
    /// A few words of praise or warning.
    pub note: String,
    pub in_library: bool,
    /// Not a source but a message (statistics, an error), or one that says
    /// nothing we know: shown as it was written.
    pub plain: bool,
}

pub fn read(name: &str, description: &str, file: &str, size: Option<u64>) -> Source {
    let name_text = clean(name);
    let text = clean(description);
    let mut source = Source::default();
    let low = name_text.to_lowercase();

    // ("[TB+]" and "[TB download]" are Torrentio's own words for it, "[TB⬇️]" is Comet's.)
    source.state = if name.contains('⚡') || name.contains("+]") {
        State::Ready
    } else if name.contains(['⏳', '⬇']) || low.contains("download]") {
        State::Waiting
    } else if low.contains("(p2p)") {
        State::Peers
    } else if low.contains("(nzb)") {
        State::Usenet
    } else if low.contains("(web)") || low.contains("(live)") || low.contains("(yt)") {
        State::Web
    } else {
        State::Unknown
    };
    if ["(info)", "(stats)", "(error)"].iter().any(|kind| low.contains(kind)) {
        source.plain = true;
        return source;
    }

    let filled = name.chars().filter(|c| *c == '★').count();
    let rated = filled + name.chars().filter(|c| matches!(c, '☆' | '⯪')).count();
    if rated > 0 {
        source.stars = Some(filled.min(5) as u8);
    }
    if let Some(quality) = between(&name_text, '〈', &['〉']) {
        source.quality = pretty_quality(quality);
    }

    let mut visual = Vec::new();
    let mut audio = Vec::new();
    let mut channels = Vec::new();
    let mut encode = String::new();
    let mut sizes = Vec::new();
    let mut languages = String::new();
    let mut origin = Vec::new();
    const TAGS: [char; 5] = ['▣', '✦', '✧', '♬', '♯'];
    for line in text.lines().map(str::trim) {
        if let Some(found) = between(line, '▣', &TAGS) {
            encode = found.to_uppercase();
        }
        for mark in ['✦', '✧'] {
            visual.extend(parts(between(line, mark, &TAGS)));
        }
        audio.extend(parts(between(line, '♬', &TAGS)));
        channels.extend(parts(between(line, '♯', &TAGS)));
        for mark in ['◈', '❖'] {
            if let Some(found) = between(line, mark, &['⇄']) {
                sizes = parts(Some(found));
                if mark == '❖' {
                    visual.push("Season pack".to_owned());
                }
            }
        }
        if let Some(found) = between(line, '⇄', &['❦', '·'])
            && let Ok(count) = found.parse::<u32>()
        {
            sizes.push(format!("{count} peers"));
        }
        if line.starts_with(['⛊', '⛉']) {
            let line = line.trim_start_matches(['⛊', '⛉']).trim();
            let line = match line.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
                Some((_, rest)) => rest,
                None => line,
            };
            origin = parts(Some(line.split('⚿').next().unwrap_or(line)));
            origin.truncate(2);
            source.from = origin.first().cloned().unwrap_or_default();
        }
        if line.starts_with(['✓', '⛿']) {
            let line = line.trim_start_matches(['✓', '⛿', ' ', '·']);
            let (said, rest) = line.split_once('»').unwrap_or((line, ""));
            languages = tidy(said).to_uppercase();
            source.note = praise(rest);
        } else if let Some((_, rest)) = line.split_once('»') {
            source.note = praise(rest);
        }
        source.in_library |= line.starts_with('☁');
    }

    // Whatever wasn't marked, from the words.
    let words = words(&format!("{name_text} {text} {file}"));
    let has = |any: &[&str]| any.iter().any(|wanted| words.iter().any(|word| word == wanted));
    source.resolution = [
        (&["4K", "2160P", "UHD"][..], "4K"),
        (&["2K", "1440P"], "1440p"),
        (&["1080P", "FHD", "1080I"], "1080p"),
        (&["720P"], "720p"),
        (&["576P"], "576p"),
        (&["480P"], "480p"),
        (&["360P"], "360p"),
    ]
    .iter()
    .find(|(any, _)| {
        // The name decides; a file can say "2160p" of what it was made from.
        let own = self::words(&name_text);
        any.iter().any(|wanted| own.iter().any(|word| word == wanted))
    })
    .map(|(_, shown)| (*shown).to_owned())
    .unwrap_or_else(|| {
        [
            (&["4K", "2160P", "UHD"][..], "4K"),
            (&["1440P"], "1440p"),
            (&["1080P"], "1080p"),
            (&["720P"], "720p"),
            (&["480P"], "480p"),
        ]
        .iter()
        .find(|(any, _)| has(any))
        .map(|(_, shown)| (*shown).to_owned())
        .unwrap_or_default()
    });
    if source.quality.is_empty() {
        source.quality = [
            (&["REMUX"][..], "Remux"),
            (&["BLURAY", "BLU-RAY", "BDRIP", "BRRIP"], "BluRay"),
            (&["WEB-DL", "WEBDL"], "WEB-DL"),
            (&["WEBRIP", "WEB-RIP"], "WEBRip"),
            (&["HDRIP"], "HDRip"),
            (&["HDTV"], "HDTV"),
            (&["DVDRIP"], "DVD"),
            (&["CAM", "HDCAM", "CAMRIP", "HDTS", "TELESYNC"], "Cam"),
            (&["WEB"], "WEB"),
        ]
        .iter()
        .find(|(any, _)| has(any))
        .map(|(_, shown)| (*shown).to_owned())
        .unwrap_or_default();
    }
    if visual.is_empty() {
        if has(&["DV", "DOVI", "DOLBYVISION"]) {
            visual.push("DV".to_owned());
        }
        if has(&["HDR10+", "HDR10PLUS"]) {
            visual.push("HDR10+".to_owned());
        } else if has(&["HDR10"]) {
            visual.push("HDR10".to_owned());
        } else if has(&["HDR"]) {
            visual.push("HDR".to_owned());
        }
        if has(&["IMAX"]) {
            visual.push("IMAX".to_owned());
        }
    }
    if audio.is_empty() {
        for (any, shown) in [
            (&["ATMOS"][..], "Atmos"),
            (&["TRUEHD"], "TrueHD"),
            (&["DTS-X", "DTS:X"], "DTS:X"),
            (&["DTS-HD", "DTSHD"], "DTS-HD"),
            (&["DTS"], "DTS"),
            (&["DD+", "DDP", "EAC3", "DDP5", "DD+5"], "DD+"),
            (&["DD", "AC3", "DD5"], "DD"),
            (&["FLAC"], "FLAC"),
            (&["AAC", "AAC2", "AAC5"], "AAC"),
        ] {
            if audio.len() < 2 && has(any) {
                audio.push(shown.to_owned());
            }
        }
    }
    if encode.is_empty() {
        encode = if has(&["HEVC", "X265", "H265", "H-265"]) {
            "HEVC"
        } else if has(&["AV1"]) {
            "AV1"
        } else {
            ""
        }
        .to_owned();
    }
    if sizes.is_empty()
        && let Some(size) = size
    {
        sizes.push(shown_size(size));
    }

    // The ones people choose by come first; there's room for about five.
    let mut badges = Vec::new();
    for tag in visual.iter().chain(&audio).chain(&channels).chain(Some(&encode)) {
        if let Some(badge) = pretty_badge(tag)
            && !badges.contains(&badge)
        {
            badges.push(badge);
        }
    }
    if badges.iter().any(|badge| badge.starts_with("HDR10")) {
        badges.retain(|badge| badge != "HDR");
    }
    badges.truncate(6);
    source.badges = badges;

    source.facts = sizes
        .into_iter()
        .chain((!languages.is_empty()).then_some(languages))
        .chain(origin)
        .collect();
    source.plain =
        source.resolution.is_empty() && source.quality.is_empty() && source.badges.is_empty();
    source
}

/// Fancy letters as plain ones, and none of the invisible ones that push
/// things around in other players. Lines stay.
pub fn clean(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut before = ' ';
    for c in text.chars() {
        if matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0xFEFF | 0xFE00..=0xFE0F)
        {
            continue;
        }
        // "ᴇɴᶜᶜ" is two words.
        if RAISED.contains(c) && !RAISED.contains(before) && before.is_alphabetic() {
            plain.push(' ');
        }
        before = c;
        plain.push(plain_letter(c));
    }
    plain
}

const RAISED: &str = "ᵃᵇᶜᵈᵉᶠᵍʰᶦⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻᴹᴷᴮᴳ";

/// The words after a "»", without the add-on's own score behind them.
fn praise(text: &str) -> String {
    let mut words = text.split_whitespace().collect::<Vec<_>>();
    if words.last().is_some_and(|last| {
        let digits = last.trim_start_matches('-');
        digits.chars().all(|c| c.is_ascii_digit()) && (digits.len() > 2 || last.starts_with('-'))
    }) || (words.len() == 1 && words[0].parse::<i64>().is_ok())
    {
        words.pop();
    }
    capital(&words.join(" "))
}

fn plain_letter(c: char) -> char {
    if c.is_ascii() {
        return c;
    }
    const FANCY: &str = "ᴀʙᴄᴅᴇғꜰɢʜɪᴊᴋʟᴍɴᴏᴘǫꞯʀꜱᴛᴜᴠᴡʏᴢᵃᵇᶜᵈᵉᶠᵍʰᶦⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻᴹᴷᴮᴳ⁰¹²³⁴⁵⁶⁷⁸⁹₀₁₂₃₄₅₆₇₈₉⁽⁾";
    const PLAIN: &str = "abcdeffghijklmnopqqrstuvwyzabcdefghiijklmnoprstuvwxyzMKBG01234567890123456789()";
    FANCY
        .chars()
        .position(|fancy| fancy == c)
        .and_then(|at| PLAIN.chars().nth(at))
        .unwrap_or(c)
}

fn between<'a>(line: &'a str, mark: char, ends: &[char]) -> Option<&'a str> {
    let (_, rest) = line.split_once(mark)?;
    let end = rest.find(|c| ends.contains(&c)).unwrap_or(rest.len());
    let found = rest[..end].trim();
    (!found.is_empty()).then_some(found)
}

fn parts(text: Option<&str>) -> Vec<String> {
    text.into_iter()
        .flat_map(|text| text.split('·'))
        .map(tidy)
        .filter(|part| !part.is_empty())
        .collect()
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters)
        .collect()
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '+' | '-' | ':')))
        .flat_map(|word| {
            // "WEB-DL" is one word, "HEVC-GROUP" is two.
            let whole = word.to_uppercase();
            let apart = whole
                .split('-')
                .filter(|_| whole.contains('-'))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            std::iter::once(whole).chain(apart)
        })
        .filter(|word| !word.is_empty())
        .collect()
}

fn pretty_quality(quality: &str) -> String {
    let quality = tidy(quality);
    match quality.to_lowercase().as_str() {
        "web-dl" | "webdl" => "WEB-DL".to_owned(),
        "webrip" => "WEBRip".to_owned(),
        "bluray" => "BluRay".to_owned(),
        "bluray remux" => "Remux".to_owned(),
        "hdtv" => "HDTV".to_owned(),
        "dvdrip" => "DVD".to_owned(),
        "cam" => "Cam".to_owned(),
        "unknown" => String::new(),
        _ => quality,
    }
}

fn pretty_badge(tag: &str) -> Option<String> {
    let tag = tidy(tag);
    Some(match tag.to_uppercase().as_str() {
        "" | "UNKNOWN" | "SDR" | "2.0" | "1.0" | "AVC" | "H264" | "X264" | "AAC" => return None,
        "DV" => "Dolby Vision".to_owned(),
        "HEVC" | "X265" | "H265" => "HEVC".to_owned(),
        "10BIT" => "10-bit".to_owned(),
        _ => tag,
    })
}

fn shown_size(bytes: u64) -> String {
    let gigabytes = bytes as f64 / 1e9;
    if gigabytes >= 1.0 {
        format!("{gigabytes:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_marked_format() {
        let source = read(
            "   4K \u{200d}    \u{200d}⚡\n  〈Web\u{200d}-\u{200d}dl〉\u{200d}     \n  ★★★☆☆            ",
            "✎  The Ramparts Of...  s₀₁·ᴇ₀₂\n▣  HEVC  ✦  DV · HDR10+  ♬  Atmos · DD+  ♯ 5.1\n◈ 7.4 GB · 41.2 ᴹᵇᵖˢ · 3d\n⛉ [TB] Torrentio · FLUX\n✓ ᴇɴ · ᴅᴜᴏ (ᴇɴ) » ʙᴇsᴛ ʀᴇʟᴇᴀsᴇ",
            "",
            None,
        );
        assert_eq!(source.state, State::Ready);
        assert_eq!(source.resolution, "4K");
        assert_eq!(source.quality, "WEB-DL");
        assert_eq!(source.stars, Some(3));
        assert_eq!(
            source.badges,
            ["Dolby Vision", "HDR10+", "Atmos", "DD+", "5.1", "HEVC"]
        );
        assert_eq!(
            source.facts,
            ["7.4 GB", "41.2 Mbps", "3d", "EN · DUO (EN)", "Torrentio", "FLUX"]
        );
        assert_eq!(source.note, "Best release");
        assert!(!source.plain && !source.in_library);
    }

    #[test]
    fn reads_the_newer_marked_format() {
        let source = read(
            "1080P\u{200d}    ⚡\n  〈Bluray〉  \n  ★★★★☆   ",
            "✎  A Long Title  s₀₁·ᴇ₀₂\n▦  24 Dec 2026\n▣  AVC ✧ 10bit  ♬ FLAC  ♯ 2.0\n❖ 1.2 / 30.4 GB · 5.1 ᴹᵇᵖˢ · 12d\n⛊ [TB] Comet · SubsPlease · Nyaa\n✓ ᴇɴ · ᴊᴀ(ᴇɴᶜᶜ) \n » ᴡᴇʙ ᴛɪᴇʀ ₀₁ ₁₆₀₀",
            "",
            None,
        );
        assert_eq!(source.quality, "BluRay");
        assert_eq!(source.badges, ["10-bit", "Season pack", "FLAC"]);
        assert_eq!(
            source.facts,
            ["1.2 / 30.4 GB", "5.1 Mbps", "12d", "EN · JA(EN CC)", "Comet", "SubsPlease"]
        );
        assert_eq!(source.note, "Web tier 01");
        assert_eq!(source.stars, Some(4));
    }

    #[test]
    fn knows_what_is_ready_from_the_addons_own_marks() {
        for (name, state) in [
            ("[TB+] Torrentio\n4k HDR", State::Ready),
            ("[TB download] Torrentio\n1080p", State::Waiting),
            ("[TB⚡] Comet 1080p", State::Ready),
            ("[TB⬇️] Comet 1080p", State::Waiting),
            ("Torrentio\n1080p", State::Unknown),
        ] {
            assert_eq!(read(name, "", "", None).state, state, "{name}");
        }
    }

    #[test]
    fn names_every_addon() {
        for addon in [
            "SeaDex", "Library", "nekoBT", "Comet", "Torznab", "StremThru Torz", "Meteor",
            "Knaben", "Torrentio", "MediaFusion", "Nuvio",
        ] {
            for shield in ["⛉", "⛊"] {
                let source = read(
                    "1080P ⚡\n  〈Web-dl〉",
                    &format!("▣  HEVC\n◈ 1.4 GB\n{shield} [TB] {addon} · Group"),
                    "",
                    None,
                );
                assert_eq!(source.facts, ["1.4 GB", addon, "Group"]);
            }
        }
    }

    #[test]
    fn reads_other_formats_from_their_words() {
        let source = read(
            "Torrentio\n1080p",
            "Some.Show.S01E02.1080p.BluRay.x265.DDP5.1-GRP\n👤 12 💾 1.4 GB",
            "",
            Some(1_400_000_000),
        );
        assert_eq!(source.resolution, "1080p");
        assert_eq!(source.quality, "BluRay");
        assert_eq!(source.badges, ["DD+", "HEVC"]);
        assert_eq!(source.facts, ["1.4 GB"]);
        assert_eq!(source.stars, None);
    }

    #[test]
    fn leaves_messages_alone() {
        assert!(read("⁽ᵉʳʳᵒʳ⁾", "Something went wrong", "", None).plain);
        assert!(read("Watch hub", "Open in the browser", "", None).plain);
    }
}
