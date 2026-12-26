//! Small signs, drawn in the manner of Apple's: round ends, even strokes. Each on 24 × 24.

use zeno::{Cap, Format, Join, Mask, Stroke, Transform};

const FULL: [(&str, &str); 7] = [
    ("play", "M8 5.2v13.6c0 .9 1 1.4 1.7 .9l10-6.800c.7-.4 .7-1.400 0-1.800l-10-6.800C9 3.800 8 4.300 8 5.200z"),
    ("pause", "M7 4h3.200v16H7z M13.800 4H17v16h-3.200z"),
    ("next", "M5 5.500v13c0 .8 .9 1.300 1.600 .8l9.400-6.500c.6-.4 .6-1.200 0-1.600L6.600 4.700C5.900 4.200 5 4.700 5 5.500z M17.500 4.500h2.500v15h-2.500z"),
    ("moon", "M20.200 14.300A8.700 8.700 0 1 1 9.700 3.800A7.200 7.200 0 0 0 20.200 14.300z"),
    ("dot", "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z"),
    ("person", "M12 3.500a4.300 4.300 0 1 0 0 8.600a4.300 4.300 0 1 0 0-8.600z M4 20.300c0-4 3.600-6.300 8-6.300s8 2.300 8 6.300c0 .5-.4 .7-.9 .7H4.900c-.5 0-.9-.2-.9-.7z"),
    ("bolt", "M13.500 2.500L5 13.600c-.3 .4 0 .9 .4 .9H11L10 21.300c-.1 .6 .6 .9 1 .5l8.400-11.200c.3-.4 0-.9-.4-.9h-5.500l1-6.700c.1-.6-.6-.9-1-.5z"),
];

const LINES: [(&str, &str); 40] = [
    ("plus", "M12 4.500v15 M4.500 12h15"),
    ("tick", "M5 12.500l4.500 4.500L19 7"),
    ("cross", "M6 6L18 18 M18 6L6 18"),
    ("find", "M10.500 4a6.500 6.500 0 1 0 0 13a6.500 6.500 0 1 0 0-13 M15.500 15.500L20.500 20.500"),
    ("list", "M8.500 6h11 M8.500 12h11 M8.500 18h11 M4.500 6h.01 M4.500 12h.01 M4.500 18h.01"),
    ("info", "M12 3.500a8.500 8.500 0 1 0 0 17a8.500 8.500 0 1 0 0-17 M12 11.200v5 M12 7.800v.01"),
    ("words", "M5 5h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M6.500 14.500h5 M14.500 14.500h3 M6.500 11h3"),
    ("sound", "M4 10v4 M8 6.500v11 M12 3.500v17 M16 7.500v9 M20 10v4"),
    ("gear", "M4 7h9 M19 7h1 M16 4.500a2.500 2.500 0 1 0 0 5a2.500 2.500 0 1 0 0-5 M4 17h1 M11 17h9 M8 14.500a2.500 2.500 0 1 0 0 5a2.500 2.500 0 1 0 0-5"),
    ("wait", "M12 4v11 M7.500 11L12 15.500L16.500 11 M5 20h14"),
    ("home", "M4 11L12 4L20 11 M6 9.500V19.500H18V9.500"),
    ("film", "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M7.500 5v14 M16.500 5v14 M3 12h4.500 M16.500 12H21"),
    ("series", "M5 8h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2z M8 4L12 8L16 4"),
    ("library", "M5 4v16 M9.500 4v16 M14 5L19 19.500"),
    ("right", "M9 5l7 7l-7 7"),
    ("left", "M15 5l-7 7l7 7"),
    ("down", "M5 9l7 7l7-7"),
    ("up", "M5 15l7-7l7 7"),
    ("back", "M4.800 7.500A9 9 0 1 1 3 12 M4.500 3v5h5"),
    ("ahead", "M19.200 7.500A9 9 0 1 0 21 12 M19.500 3v5h-5"),
    ("more", "M5 12h.01 M12 12h.01 M19 12h.01"),
    ("wifi", "M3 9.500a13 13 0 0 1 18 0 M6.300 13a8.300 8.300 0 0 1 11.400 0 M9.500 16.300a3.700 3.700 0 0 1 5 0 M12 19.500h.01"),
    ("cable", "M12 3v7 M6 21v-5h12v5 M12 10v6 M9 3h6v4H9z"),
    ("offline", "M3 9.500a13 13 0 0 1 18 0 M6.300 13a8.300 8.300 0 0 1 11.400 0 M12 19.500h.01 M4 4L20 20"),
    ("blue", "M7 7.500L17 16.500L12 21V3L17 7.500L7 16.500"),
    ("power", "M12 3v8.500 M7 6.200a8 8 0 1 0 10 0"),
    ("switch", "M4 6h9v12H4z M16.500 7.500v9 M20 9v6"),
    ("grid", "M4.500 4.500h6v6h-6z M13.500 4.500h6v6h-6z M4.500 13.500h6v6h-6z M13.500 13.500h6v6h-6z"),
    ("picture", "M5 4.500h14a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-11a2 2 0 0 1 2-2z M3.500 16L9 10.500L13.500 15L16 12.500L20.500 17 M15.500 8.500h.01"),
    ("clock", "M12 3.500a8.500 8.500 0 1 0 0 17a8.500 8.500 0 1 0 0-17 M12 7.500V12L15 14"),
    ("eye", "M2.500 12C5 7.500 8.500 5.500 12 5.500S19 7.500 21.500 12C19 16.500 15.500 18.500 12 18.500S5 16.500 2.500 12 M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6"),
    ("hidden", "M2.500 12C5 7.500 8.500 5.500 12 5.500S19 7.500 21.500 12C19 16.500 15.500 18.500 12 18.500S5 16.500 2.500 12 M4 4L20 20"),
    ("bin", "M5 7h14 M9.500 7V4.500h5V7 M7 7l.8 13h8.400L17 7 M10.500 11v5.500 M13.500 11v5.500"),
    ("move", "M12 3.500v17 M3.500 12h17 M9.500 6L12 3.500L14.500 6 M9.500 18L12 20.500L14.500 18 M6 9.500L3.500 12L6 14.500 M18 9.500L20.500 12L18 14.500"),
    ("remote", "M9 3h6a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z M12 7.500h.01 M10 13h4 M10 16.500h4"),
    ("screen", "M5 4.500h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2z M8.500 21h7"),
    ("disk", "M4 14.500h16v5H4z M4 14.500L6.500 5h11L20 14.500 M16.500 17h.01"),
    ("dock", "M5 4.500h14a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-11a2 2 0 0 1 2-2z M7 15.500h10"),
    ("open", "M9 5H5v14h14v-4 M13 4.500h6.500V11 M19 5L11 13"),
    ("again", "M19.500 12a7.500 7.500 0 1 1-2.300-5.400 M19.500 3.500V7.500H15.500"),
];

/// White, as much of it as there is of the sign.
pub fn draw(name: &str, px: u32) -> Vec<u8> {
    let k = px as f32 / 24.;
    let scale = Some(Transform::scale(k, k));
    let mut ink = vec![0u8; (px * px) as usize];
    if let Some((_, path)) = FULL.iter().find(|(sign, _)| *sign == name) {
        Mask::new(*path).format(Format::Alpha).size(px, px).transform(scale).render_into(&mut ink, None);
    } else if let Some((_, path)) = LINES.iter().find(|(sign, _)| *sign == name) {
        let mut stroke = Stroke::new(2.1);
        stroke.cap(Cap::Round).join(Join::Round);
        Mask::new(*path).format(Format::Alpha).size(px, px).transform(scale).style(stroke).render_into(&mut ink, None);
    }
    ink.into_iter().flat_map(|a| [a; 4]).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_sign_shows_something() {
        for name in super::FULL.iter().chain(&super::LINES).map(|(name, _)| *name) {
            let ink = super::draw(name, 48);
            assert!(ink.iter().filter(|a| **a > 200).count() > 40, "{name} is empty");
        }
    }
}
