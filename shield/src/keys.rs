//! Apple's keyboard for a remote: all of it in one line.

use tvkit::*;

const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzæøå";
const NUMBERS: &str = "1234567890-_.,:'&!?";
const STEP: f32 = 44.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Mic,
    /// To the numbers, or back to the letters.
    Other,
    Letter(char),
    Space,
    Delete,
    Done,
}

#[derive(Clone, Default)]
pub struct Keys {
    pub at: usize,
    numbers: bool,
    /// A microphone; "Done" at the end.
    pub mic: bool,
    pub done: bool,
}

impl Keys {
    pub fn all(&self) -> Vec<Key> {
        let letters = if self.numbers { NUMBERS } else { LETTERS };
        let mut all = Vec::with_capacity(40);
        if self.mic {
            all.push(Key::Mic);
        }
        all.push(Key::Other);
        all.extend(letters.chars().map(Key::Letter));
        all.extend([Key::Space, Key::Delete]);
        if self.done {
            all.push(Key::Done);
        }
        all
    }

    /// The first letter is where one begins.
    pub fn new(mic: bool, done: bool) -> Self {
        Self { at: usize::from(mic) + 1, numbers: false, mic, done }
    }

    /// Left or right. False when there is no more that way.
    pub fn go(&mut self, key: &str) -> bool {
        let most = self.all().len() - 1;
        match key {
            "left" if self.at > 0 => self.at -= 1,
            "right" if self.at < most => self.at += 1,
            _ => return false,
        }
        true
    }

    /// What OK types here. (The numbers and the letters are its own business.)
    pub fn ok(&mut self) -> Option<Key> {
        let key = self.all().get(self.at).copied()?;
        if key == Key::Other {
            self.numbers = !self.numbers;
            return None;
        }
        Some(key)
    }

    fn wide(key: Key) -> f32 {
        match key {
            Key::Mic => 68.,
            Key::Other => 88.,
            Key::Letter(_) => STEP,
            Key::Space => 112.,
            Key::Delete => 118.,
            Key::Done => 112.,
        }
    }

    /// `on`: the remote is here.
    pub fn draw(&self, g: &mut Gfx, y: f32, on: bool, there: f32) {
        let all = self.all();
        let whole: f32 = all.iter().map(|key| Self::wide(*key)).sum();
        let wide = g.glide("keys wide", 0, whole, 2.6);
        let left = W / 2. - wide / 2.;
        g.glass(rect(left - 30., y - 43., wide + 60., 86.), Glass { alpha: there, ..Default::default() });
        let mut x = W / 2. - whole / 2.;
        let places: Vec<(f32, f32)> = all
            .iter()
            .map(|key| {
                let w = Self::wide(*key);
                x += w;
                (x - w / 2., w)
            })
            .collect();
        let (at, w) = places.get(self.at).copied().unwrap_or((W / 2., STEP));
        let w = w.max(54.);
        let (x, w) = (g.spring("letter x", 0, at, 3.6, 0.86), g.spring("letter w", 0, w, 3.6, 0.86));
        let lit = g.glide("letter", 0, if on { 1. } else { 0. }, 3.);
        let press = g.glide("press", 0, 0., 5.);
        let mark = rect(x - w / 2., y - 32., w, 64.).times(1.04 - 0.06 * press);
        g.shadow(mark.moved(0., 6.), 22., 30., 0.25 * lit * there);
        g.rect(mark, 22., white(lit * 0.96 * there));
        for (i, (key, (cx, _))) in all.iter().zip(places).enumerate() {
            let near = if i == self.at { lit } else { 0. };
            let ink = fade(mix(white(0.88), INK, near), there);
            let small = font(25., 600).center().color(ink);
            match key {
                Key::Letter(letter) => {
                    g.text(&letter.to_string(), cx, y, font(31., 600).center().color(ink));
                }
                Key::Mic => g.sign("mic", cx, y, 34., ink),
                Key::Other => {
                    g.text(if self.numbers { "abc" } else { "123" }, cx, y, small);
                }
                Key::Space => {
                    g.text("space", cx, y, small);
                }
                Key::Delete => {
                    g.text("delete", cx, y, small);
                }
                Key::Done => {
                    g.text("done", cx, y, small.color(fade(mix([0.35, 0.68, 1., 1.], INK, near), there)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_numbers() {
        let mut keys = Keys::new(true, true);
        assert_eq!(keys.ok(), Some(Key::Letter('a')));
        assert!(keys.go("left"));
        assert_eq!(keys.ok(), None);
        assert!(keys.go("right"));
        assert_eq!(keys.ok(), Some(Key::Letter('1')));
        keys.at = 0;
        assert!(!keys.go("left"));
        assert_eq!(keys.ok(), Some(Key::Mic));
        keys.at = keys.all().len() - 1;
        assert!(!keys.go("right"));
        assert_eq!(keys.ok(), Some(Key::Done));
    }
}
