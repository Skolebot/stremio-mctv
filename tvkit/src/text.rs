//! Words as pictures: set once, kept as long as they are shown.

use crate::gfx::{Font, Tex};
use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap, fontdb};
use std::{collections::HashMap, sync::Arc};

pub struct Word {
    pub tex: Tex,
    /// Of the letters themselves; around them is a little room.
    pub wide: f32,
    pub middle: f32,
    pub pad: f32,
    used: u64,
}

#[derive(Eq, Hash, PartialEq)]
struct Key {
    words: String,
    size: u32,
    weight: u16,
    wide: u32,
    lines: usize,
    align: u32,
    leading: u32,
}

pub struct Text {
    fonts: FontSystem,
    ink: SwashCache,
    made: HashMap<Key, Word>,
    all_fonts: bool,
}

impl Text {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        for font in [
            &include_bytes!("../fonts/Inter-Medium.otf")[..],
            include_bytes!("../fonts/Inter-SemiBold.otf"),
            include_bytes!("../fonts/Inter-Bold.otf"),
            include_bytes!("../fonts/Inter-ExtraBold.otf"),
        ] {
            db.load_font_source(fontdb::Source::Binary(Arc::new(font)));
        }
        Self { fonts: FontSystem::new_with_locale_and_db("en-US".into(), db), ink: SwashCache::new(), made: HashMap::new(), all_fonts: false }
    }

    pub fn clear(&mut self) {
        self.made.clear();
    }

    /// The television's own fonts, only once a letter turns up that Inter doesn't have.
    fn more_fonts(&mut self, words: &str) {
        let plain = |c: char| (c as u32) < 0x250 || matches!(c as u32, 0x370..=0x52F | 0x1E00..=0x1EFF | 0x2000..=0x22FF | 0x2500..=0x26FF);
        if self.all_fonts || words.chars().all(plain) {
            return;
        }
        self.all_fonts = true;
        for folder in ["/system/fonts", "/usr/share/fonts"] {
            self.fonts.db_mut().load_fonts_dir(folder);
        }
    }

    fn set(&mut self, words: &str, font: Font, res: f32) -> Buffer {
        self.more_fonts(words);
        let size = font.size * res;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, (size * font.leading).round()));
        let wide = (font.wide > 0.).then_some(font.wide * res);
        buffer.set_wrap(&mut self.fonts, if font.lines > 1 { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(&mut self.fonts, wide, None);
        // Apple's letters stand closer the larger they are.
        let closer = if font.size >= 60. { -0.022 } else if font.size >= 34. { -0.014 } else { -0.006 };
        let attrs = Attrs::new().family(Family::Name("Inter")).weight(Weight(font.weight)).letter_spacing(closer);
        buffer.set_text(&mut self.fonts, words, &attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    fn fits(buffer: &Buffer, font: Font, res: f32) -> bool {
        let mut runs = 0;
        let mut wide = 0f32;
        for run in buffer.layout_runs() {
            runs += 1;
            wide = wide.max(run.line_w);
        }
        runs <= font.lines.max(1) && (font.wide <= 0. || wide <= font.wide * res + 0.5)
    }

    pub fn count(&mut self, words: &str, font: Font, res: f32) -> usize {
        self.set(words, font, res).layout_runs().count().min(font.lines.max(1))
    }

    pub fn get(&mut self, words: &str, font: Font, res: f32, frame: u64, upload: impl Fn(u32, u32, &[u8]) -> Tex) -> Option<&Word> {
        let many = |v: f32| (v * 100.).round() as u32;
        let align = if font.lines > 1 { font.align } else { 0. };
        let key = Key { words: words.to_owned(), size: many(font.size), weight: font.weight, wide: many(font.wide), lines: font.lines, align: many(align), leading: many(font.leading) };
        if !self.made.contains_key(&key) {
            let mut buffer = self.set(words, font, res);
            if font.wide > 0. && !Self::fits(&buffer, font, res) {
                // Shortened until it fits, a half at a time.
                let letters: Vec<char> = words.chars().collect();
                // (What ends in a full stop or a dash ends in the three dots alone.)
                let cut = |many: usize| letters[..many].iter().collect::<String>().trim_end_matches(|c: char| c.is_whitespace() || ".,;:·–—-".contains(c)).to_owned() + "…";
                let (mut low, mut high) = (0, letters.len());
                while low + 1 < high {
                    let half = (low + high) / 2;
                    buffer = self.set(&cut(half), font, res);
                    if Self::fits(&buffer, font, res) { low = half } else { high = half }
                }
                buffer = self.set(&cut(low), font, res);
            }
            let pad = (font.size * res * 0.25).ceil();
            let wide = buffer.layout_runs().map(|run| run.line_w).fold(0., f32::max);
            let tall = buffer.layout_runs().map(|run| run.line_top + run.line_height).fold(0., f32::max);
            let (w, h) = ((wide + 2. * pad).ceil().max(1.) as usize, (tall + 2. * pad).ceil().max(1.) as usize);
            if w > 8000 || h > 8000 {
                return None;
            }
            let mut bytes = vec![0u8; w * h * 4];
            for run in buffer.layout_runs() {
                let shift = (wide - run.line_w) * align;
                for glyph in run.glyphs {
                    let glyph = glyph.physical((pad + shift, pad), 1.);
                    let base = run.line_y as i32;
                    self.ink.with_pixels(&mut self.fonts, glyph.cache_key, Color::rgb(255, 255, 255), |x, y, color| {
                        let (x, y) = (glyph.x + x, base + glyph.y + y);
                        if x < 0 || y < 0 || x as usize >= w || y as usize >= h || color.a() == 0 {
                            return;
                        }
                        let at = (y as usize * w + x as usize) * 4;
                        let a = u32::from(color.a());
                        for (i, part) in [color.r(), color.g(), color.b(), 255].into_iter().enumerate() {
                            let under = u32::from(bytes[at + i]) * (255 - a) / 255;
                            bytes[at + i] = (u32::from(part) * a / 255 + under).min(255) as u8;
                        }
                    });
                }
            }
            let line = (font.size * res * font.leading).round();
            let word = Word { tex: upload(w as u32, h as u32, &bytes), wide, middle: pad + line / 2., pad, used: frame };
            return Some(self.made.entry(key).or_insert(word));
        }
        let word = self.made.get_mut(&key)?;
        word.used = frame;
        Some(word)
    }

    /// What wasn't shown for a few seconds goes.
    pub fn tidy(&mut self, frame: u64) {
        if frame % 120 == 0 && self.made.len() > 160 {
            self.made.retain(|_, word| word.used + 240 > frame);
        }
    }
}
