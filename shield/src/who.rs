//! "Who's Watching?": the account's profiles in a row that grows where the remote is, a PIN on the keys of a phone,
//! and changing a profile. What it does and how it looks, both. (The PC app's twin: `stremio_profiles.slint`.)

use crate::{
    app::{Page, Tv, later},
    draw::busy,
    env,
    pictures::{self, Size},
    profile_card::CORNER,
    profiles::{self, Account, Form, Person},
};
use std::{f32::consts::PI, time::{Duration, Instant}};
use tvkit::*;

const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzæøå";
const HOLD: Duration = Duration::from_millis(520);
const LEAVES: f32 = 0.55;
const SMALL_MOST: f32 = 196.;
const LARGE: f32 = 344.;
const GAP: f32 = 38.;
const REACH: f32 = 2.4;
/// Where the pictures stand on.
const FLOOR: f32 = 690.;
/// A point of the keypad (it is 300 × 336 of them).
const K: f32 = 1.72;
const PAD: (f32, f32) = (W / 2. - 150. * K, 442.);
const GREY: [[f32; 3]; 4] = [[0.23, 0.24, 0.27], [0.16, 0.17, 0.20], [0.20, 0.21, 0.25], [0.14, 0.15, 0.17]];

/// The keys: 0 to 8 are 1 to 9, then 0, then Delete.
type Key = usize;

#[derive(Default)]
pub struct Who {
    /// Somebody has to say it first: there is nothing to go back to.
    pub gate: bool,
    account: Account,
    here: String,
    at: usize,
    came: Option<Instant>,
    /// Whose PIN is asked for.
    pin: Option<Pin>,
    busy: bool,
    error: String,
    down: Option<Instant>,
    held: bool,
    editing: bool,
    sheet: Option<Sheet>,
    /// Somebody was let in: it goes away over what comes.
    leaves: Option<Instant>,
    /// Down at the button below the row.
    below: bool,
}

impl Who {
    /// Where the remote is here.
    pub fn mark(&self) -> usize {
        self.at + 100 * usize::from(self.below) + self.pin.as_ref().map_or(0, |pin| 1000 * (pin.key + 1)) + self.sheet.as_ref().map_or(0, |sheet| 100_000 * (1 + sheet.row * 40 + sheet.col + 1000 * sheet.letter.map_or(0, |letter| letter + 1)))
    }
}

struct Pin {
    typed: String,
    key: Key,
    since: Instant,
    wrong: Option<Instant>,
    /// It is a new one, for the sheet.
    new: bool,
}

impl Pin {
    fn new(new: bool) -> Self {
        Self { typed: String::new(), key: 4, since: now(), wrong: None, new }
    }
}

struct Sheet {
    form: Form,
    main: bool,
    has_pin: bool,
    row: usize,
    col: usize,
    /// The name is being typed, and which letter the remote is on.
    letter: Option<usize>,
    sure: bool,
}

impl Sheet {
    /// Name, PIN, add-ons (not the main one's), and the buttons.
    fn rows(&self) -> &'static [&'static str] {
        if self.main { &["", "", "Name", "PIN", ">"] } else { &["", "", "Name", "PIN", "May Change Its Add-ons", ">"] }
    }
    fn buttons(&self) -> &'static [&'static str] {
        if self.main || self.form.id.is_empty() { &["Save"] } else { &["Save", "Delete Profile"] }
    }
    fn protected(&self) -> bool {
        self.form.pin.as_ref().map_or(self.has_pin, |pin| !pin.is_empty())
    }
}

impl Tv {
    /// Shows who there is. `gate`: before anything else.
    pub fn ask_who(&mut self, gate: bool) {
        let Some(account) = profiles::account().filter(Account::several) else { return };
        if self.page == Page::Playing {
            return;
        }
        let here = profiles::here().map(|(id, _)| id).unwrap_or_default();
        let at = account.people.iter().position(|person| person.id == here).unwrap_or(0);
        self.who = Who { gate, account, here, at, ..Who::default() };
        self.side = None;
        self.page = Page::Who;
        if !gate {
            profiles::look_again();
        }
    }

    pub fn people_came(&mut self) {
        let Some(account) = profiles::account() else { return };
        if self.page == Page::Who && account != self.who.account {
            let on = self.who.account.people.get(self.who.at).map(|person| person.id.clone());
            self.who.at = on.and_then(|id| account.people.iter().position(|person| person.id == id)).unwrap_or(self.who.at).min(account.people.len().saturating_sub(1));
            self.who.account = account;
        }
    }

    /// The internet is back: that it wasn't there needn't be said any more.
    pub fn who_again(&mut self) {
        if self.who.error == profiles::NO_INTERNET {
            self.who.error.clear();
        }
    }

    pub fn who_busy(&self) -> bool {
        self.who.busy
    }

    /// It is going away, or there: it wants to be drawn.
    pub fn who_seen(&self) -> bool {
        self.page == Page::Who || self.who.leaves.is_some()
    }

    pub fn who_key(&mut self, key: &str, press: Press) {
        let who = &mut self.who;
        if key == "ok" && who.pin.is_none() && who.sheet.is_none() && !who.below {
            // A click is only known when it is let go: held for longer it is something else.
            match press {
                Press::Down if !who.busy => {
                    who.down = Some(now());
                    who.held = false;
                    after("who held", HOLD, Tv::who_held);
                }
                Press::Up if who.down.take().is_some() && !who.held => {
                    cancel("who held");
                    self.who_chosen();
                }
                _ => {}
            }
            return;
        }
        if press == Press::Up || (press == Press::Again && matches!(key, "ok" | "back")) {
            return;
        }
        if who.busy {
            return;
        }
        if who.pin.is_some() {
            return self.pin_key(key);
        }
        if who.sheet.is_some() {
            return self.sheet_key(key);
        }
        let last = who.account.people.len().saturating_sub(1);
        match key {
            "left" if !who.below && who.at > 0 => who.at -= 1,
            "right" if !who.below && who.at < last => who.at += 1,
            "down" if !who.gate && !who.account.people.is_empty() => who.below = true,
            "up" => who.below = false,
            "ok" => self.who_button(),
            "back" if who.editing => who.editing = false,
            "back" if who.below => who.below = false,
            "back" if who.gate => crate::player::tell(crate::player::Order::Leave),
            "back" => self.who_leaves(),
            // Numbers from a keyboard: whoever is in front types their PIN already.
            digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
                if who.account.people.get(who.at).is_some_and(|person| person.has_pin && !person.locked) && !who.editing {
                    who.pin = Some(Pin::new(false));
                    self.number(digit);
                }
                return;
            }
            _ => return,
        }
        self.who.error.clear();
    }

    fn who_held(&mut self) {
        let who = &mut self.who;
        if who.down.is_none() || self.page != Page::Who {
            return;
        }
        who.held = true;
        who.error.clear();
        if who.editing {
            who.editing = false;
        } else if who.gate && who.here == who.account.main {
            who.error = "Open the main profile first to edit profiles.".to_owned();
        } else if who.here != who.account.main {
            who.error = "Only the main profile can edit profiles.".to_owned();
        } else {
            who.editing = true;
        }
    }

    fn who_button(&mut self) {
        let who = &mut self.who;
        if who.editing {
            who.editing = false;
            who.below = false;
        } else if who.here == who.account.main && who.account.people.len() < who.account.room {
            who.sheet = Some(Sheet { form: Form { avatar: Some(who.account.people.len() as i32 % profiles::PICTURES), manages_addons: true, ..Form::default() }, main: false, has_pin: false, row: 2, col: 0, letter: None, sure: false });
        } else {
            self.who_leaves();
        }
    }

    fn who_chosen(&mut self) {
        let who = &mut self.who;
        let Some(person) = who.account.people.get(who.at).cloned() else { return };
        who.error.clear();
        if who.editing {
            who.sheet = Some(Sheet {
                main: person.id == who.account.main,
                has_pin: person.has_pin,
                form: Form { id: person.id, name: person.name, avatar: person.avatar, pin: None, manages_addons: person.manages_addons },
                row: 2,
                col: 0,
                letter: None,
                sure: false,
            });
            return;
        }
        self.pushed = true;
        if person.locked {
            who.error = "This profile isn’t available right now.".to_owned();
        } else if person.has_pin {
            who.pin = Some(Pin::new(false));
        } else {
            self.let_in(person.id, String::new());
        }
    }

    fn let_in(&mut self, id: String, pin: String) {
        self.who.busy = true;
        env::spawn(async move {
            let done = profiles::open(&id, &pin).await;
            if let Ok(another) = &done {
                tracing::info!(another, "a Stremio profile was opened");
            }
            later(move |tv| {
                tv.who.busy = false;
                match done {
                    Ok(another) => {
                        if another {
                            tv.start_over();
                        }
                        tv.who_leaves();
                    }
                    Err(why) => {
                        if let Some(pin) = &mut tv.who.pin {
                            pin.typed.clear();
                            pin.wrong = Some(now());
                        }
                        tv.who.error = why;
                    }
                }
            });
        });
    }

    fn who_leaves(&mut self) {
        self.who.leaves = Some(now());
        self.who.gate = false;
        self.after_who();
    }

    fn number(&mut self, digit: &str) {
        let who = &mut self.who;
        let Some(pin) = &mut who.pin else { return };
        if pin.typed.len() >= 4 {
            return;
        }
        pin.typed.push_str(digit);
        pin.key = match digit { "0" => 9, digit => digit.parse::<usize>().unwrap_or(5) - 1 };
        who.error.clear();
        if pin.typed.len() < 4 {
            return;
        }
        let typed = pin.typed.clone();
        if pin.new {
            // (The last dot is seen before it goes.)
            after("who pin", Duration::from_millis(260), move |tv: &mut Tv| {
                tv.who.pin = None;
                if let Some(sheet) = &mut tv.who.sheet {
                    sheet.form.pin = Some(typed);
                }
            });
        } else if let Some(person) = who.account.people.get(who.at) {
            let id = person.id.clone();
            self.let_in(id, typed);
        }
    }

    fn pin_key(&mut self, key: &str) {
        let Some(pin) = &mut self.who.pin else { return };
        match (key, pin.key) {
            ("up", 9) => pin.key = 7,
            ("up", 10) => pin.key = 8,
            ("up", at @ 3..) => pin.key = at - 3,
            ("down", 0..=5) => pin.key += 3,
            ("down", 8) => pin.key = 10,
            ("down", 6 | 7) => pin.key = 9,
            ("left", 10) => pin.key = 9,
            ("left", at) if at < 9 && at % 3 > 0 => pin.key -= 1,
            ("right", 9) => pin.key = 10,
            ("right", at) if at < 9 && at % 3 < 2 => pin.key += 1,
            ("ok", 10) => {
                pin.typed.pop();
            }
            ("ok", at) => {
                self.pushed = true;
                let digit = (at + 1) % 10;
                self.number(&digit.to_string());
            }
            ("delete", _) => {
                pin.typed.pop();
            }
            ("back", _) => {
                self.who.pin = None;
                self.who.error.clear();
            }
            (digit, _) if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => self.number(digit),
            _ => {}
        }
    }

    fn sheet_key(&mut self, key: &str) {
        let Some(sheet) = &mut self.who.sheet else { return };
        self.who.error.clear();
        if let Some(letter) = sheet.letter {
            let many = LETTERS.chars().count();
            let name = &mut sheet.form.name;
            // Names begin large.
            let mut add = |c: char| {
                if name.chars().count() < 20 {
                    let large = name.is_empty() || name.ends_with([' ', '-']);
                    if large { name.extend(c.to_uppercase()) } else { name.push(c) }
                }
            };
            match key {
                "left" => sheet.letter = Some(letter.saturating_sub(1)),
                "right" => sheet.letter = Some((letter + 1).min(many + 2)),
                "ok" => match LETTERS.chars().nth(letter) {
                    Some(c) => add(c),
                    None if letter == many => add(' '),
                    None if letter == many + 1 => {
                        name.pop();
                    }
                    None => sheet.letter = None,
                },
                "delete" => {
                    name.pop();
                }
                "back" | "down" | "up" => sheet.letter = None,
                other => {
                    if let Some(c) = other.chars().next().filter(|c| other.chars().count() == 1 && (c.is_alphanumeric() || *c == ' ')) {
                        add(c);
                    }
                }
            }
            return;
        }
        let rows = sheet.rows();
        let buttons = sheet.buttons().len();
        let across = |row: usize| match row { 0 | 1 => 6, row if rows[row] == ">" => buttons, _ => 1 };
        match key {
            "up" if sheet.row > 0 => sheet.row -= 1,
            "down" if sheet.row + 1 < rows.len() => sheet.row += 1,
            "left" => sheet.col = sheet.col.saturating_sub(1),
            "right" => sheet.col = (sheet.col + 1).min(across(sheet.row) - 1),
            "back" => {
                self.who.sheet = None;
                return;
            }
            "ok" => {
                self.pushed = true;
                match rows[sheet.row] {
                    "" => sheet.form.avatar = Some((sheet.row * 6 + sheet.col) as i32),
                    "Name" => sheet.letter = Some(0),
                    "PIN" if sheet.protected() => sheet.form.pin = Some(String::new()),
                    "PIN" => self.who.pin = Some(Pin::new(true)),
                    ">" if sheet.col == 0 => self.keep_form(false),
                    ">" if sheet.sure => self.keep_form(true),
                    ">" => sheet.sure = true,
                    _ => sheet.form.manages_addons = !sheet.form.manages_addons,
                }
                return;
            }
            _ => {}
        }
        sheet.sure = false;
        sheet.col = sheet.col.min(across(sheet.row) - 1);
    }

    fn keep_form(&mut self, gone: bool) {
        let Some(sheet) = &self.who.sheet else { return };
        let form = sheet.form.clone();
        self.who.busy = true;
        env::spawn(async move {
            let done = profiles::save(&form, gone).await;
            later(move |tv| {
                tv.who.busy = false;
                match done {
                    Ok(()) => {
                        tv.who.sheet = None;
                        tv.who.below = false;
                    }
                    Err(why) => tv.who.error = why,
                }
            });
        });
    }
}

// ------------------------------------------------------------------------------- how it looks

/// Everybody small in a row; `w` is where the wave is, counted in people.
struct Row {
    many: f32,
    small: f32,
    w: f32,
}

impl Row {
    fn near(&self, i: f32) -> f32 {
        ((i - self.w) / REACH).clamp(-1., 1.)
    }
    fn size(&self, i: f32) -> f32 {
        self.small + (LARGE - self.small) * (0.5 + 0.5 * (PI * self.near(i)).cos())
    }
    /// (The same curve: what the neighbours grow by is just what they move aside.)
    fn aside(&self, i: f32) -> f32 {
        i * (self.small + GAP) + (LARGE - self.small) * REACH * (0.5 * self.near(i) + 0.159_155 * (PI * self.near(i)).sin())
    }
    /// The whole row is always in the middle, whoever is large.
    fn x(&self, i: f32) -> f32 {
        let last = self.many - 1.;
        let (left, right) = (self.aside(0.) - self.size(0.) / 2., self.aside(last) + self.size(last) / 2.);
        W / 2. + self.aside(i) - (left + right) / 2.
    }
}

/// Up from nothing and a little further, then back: as things arrive on an iPhone.
fn arrives(t: f32) -> f32 {
    let t = t.clamp(0., 1.) - 1.;
    1. + 2.3 * t * t * t + 1.3 * t * t
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub fn frame(tv: &mut Tv, g: &mut Gfx) {
    let gone = tv.who.leaves.map_or(0., |when| since(when).as_secs_f32() / LEAVES);
    if gone >= 1. {
        tv.who = Who::default();
        return;
    }
    // (The light never stands still.)
    g.moving = true;
    let there = 1. - smooth(gone);
    let who = &mut tv.who;
    let came = since(*who.came.get_or_insert_with(now)).as_secs_f32() - 0.08;
    let people = &who.account.people;
    let many = people.len().max(1);
    let alone = (who.pin.as_ref().is_some_and(|pin| !pin.new) || who.busy && who.sheet.is_none() || gone > 0.) && who.sheet.is_none();
    let small = SMALL_MOST.min((W - 160. - (many as f32 - 1.) * GAP - 0.8 * REACH * LARGE) / (many as f32 - 0.8 * REACH).max(1.));
    let row = Row { many: many as f32, small, w: g.spring("who at", 0, who.at as f32, 1.9, 0.92) };

    // The room, in the colours of whoever is chosen.
    let tones = people.get(who.at).and_then(|person| pictures::tones(&person.picture())).unwrap_or(GREY);
    let tones = std::array::from_fn(|i| std::array::from_fn(|c| g.glide("who tone", i * 3 + c, tones[i][c], 0.65)));
    let bright = g.glide("who bright", 0, if alone { 0.5 } else { row.x(who.at as f32) / W }, 0.8);
    g.room(&tones, (g.now / 90.).fract() as f32, bright, there);

    let open = g.glide("who alone", 0, if alone { 1. } else { 0. }, 2.0);
    let front = g.spring("who front", 0, if alone && gone == 0. { 1. } else if gone > 0. { open } else { 0. }, 1.7, 0.86);
    let dimmed = g.glide("who sheet", 0, if who.sheet.is_some() { 1. } else { 0. }, 2.6);
    // (Everything makes room for a new PIN.)
    let aside = g.glide("who aside", 0, if who.pin.as_ref().is_some_and(|pin| pin.new) { 1. } else { 0. }, 3.);
    let title = if who.editing { "Edit Profiles" } else { "Who’s Watching?" };
    let seen = smooth((came - 0.16) / 0.35) * (1. - open * 1.6).max(0.) * there * (1. - aside);
    g.text(title, W / 2., 212., font(68., 700).center().color(white(seen)));

    // A wrong PIN: the picture shakes its head, and the dots with it.
    let shaken = who.pin.as_ref().and_then(|pin| pin.wrong).map_or(1., |when| since(when).as_secs_f32() / 0.5).min(1.);
    let shake = (shaken * PI * 6.).sin() * (1. - shaken) * 26.;
    let trembles = g.glide("who trembles", 0, if who.editing && who.sheet.is_none() { 1. } else { 0. }, 3.);
    let press = g.glide("press", 0, 0., 5.);
    let sunk = g.glide("who sunk", 0, if who.down.is_some() { 1. } else { 0. }, 1.6);

    // Whoever is chosen last, over the others.
    for i in (0..people.len()).filter(|i| *i != who.at).chain(Some(who.at).filter(|i| *i < people.len())) {
        let person = &people[i];
        let chosen = i == who.at;
        // One after the other, the chosen one first.
        let come = arrives((came - 0.07 * i.abs_diff(who.at) as f32) / 0.52);
        let seen = ((came - 0.07 * i.abs_diff(who.at) as f32) / 0.24).clamp(0., 1.) * there * (1. - aside) * if chosen { 1. } else { (1. - open * 1.5).max(0.) };
        if seen <= 0.004 {
            continue;
        }
        let side = row.size(i as f32);
        let mut x = row.x(i as f32) + if i < who.at { -46. } else { 46. } * if chosen { 0. } else { open };
        let mut y = FLOOR - side / 2.;
        let mut size = side;
        if chosen {
            // To the middle, and up: the keys need room.
            x = lerp(x, W / 2., front) + shake;
            y = lerp(y, 236., front);
            size = lerp(size, 300., front) * (1. + 0.16 * smooth(gone)) * (1. - 0.05 * press - 0.07 * sunk);
        } else {
            size *= 1. - 0.14 * open;
        }
        size *= 0.6 + 0.4 * come;
        y += 60. * (1. - come.min(1.));
        // Held for a while everybody trembles, as apps do on an iPhone.
        let t = g.now as f32;
        let beat = (t * (4.1 - 0.13 * (i * 7 % 5) as f32) + i as f32 * 0.38) * 2. * PI;
        let (dx, dy) = (beat.sin() * 1.7 * trembles, (beat * 1.13 + 1.).cos() * 1.5 * trembles);
        let to = rect(x + dx - size / 2., y + dy - size / 2., size, size);
        face(g, who.here == person.id, person, to, i, chosen, seen, trembles * beat.cos(), who.editing, tv.lean, dimmed);
    }

    // Below the row: what is wrong, or what else there is.
    let who = &tv.who;
    if who.pin.is_none() && who.sheet.is_none() && !who.error.is_empty() {
        g.text(&who.error, W / 2., FLOOR + 92., font(29., 500).center().color([1., 0.45, 0.42, there]));
    }
    if who.busy && who.pin.is_none() && who.sheet.is_none() {
        busy(g, W / 2., 480.);
    }
    if !alone && who.sheet.is_none() && !who.gate {
        let main = who.here == who.account.main;
        let words = if who.editing { "Done" } else if main && who.account.people.len() < who.account.room { "Add Profile" } else { "Cancel" };
        let seen = smooth((came - 0.5) / 0.4) * there;
        if main {
            g.text(if who.editing { "Choose a profile to edit" } else { "Press and hold OK on a profile to edit it" }, W / 2., 894., font(26., 500).center().color(white(0.55 * seen)));
        }
        if seen > 0.6 {
            g.look();
            crate::draw::button(g, 31, rect(W / 2. - 150., 936., 300., 76.), who.below, "", words);
        }
    }
    if dimmed > 0.01 {
        sheet(tv, g, dimmed, 1. - aside);
    }
    if tv.who.pin.is_some() || g.glide("who pad", 0, 0., 3.) > 0.01 {
        pad(tv, g, shake, there);
    }
}

#[allow(clippy::too_many_arguments)]
fn face(g: &mut Gfx, current: bool, person: &Person, to: Rect, i: usize, chosen: bool, seen: f32, wobble: f32, editing: bool, from: crate::app::Lean, dimmed: f32) {
    let on = g.glide("who on", i, if chosen { 1. } else { 0. }, 2.6);
    let link = person.picture();
    let picture = pictures::get(g, &link, Size::Card);
    let tones = pictures::tones(&link).unwrap_or(GREY);
    let size = to.w;
    let tilt = crate::draw::lean(g, 0x3b0 + i, chosen, from);
    let tilt = (tilt.0 + wobble * 0.05, tilt.1);
    // Whoever is chosen shines in their own colours: far around, and close to the edge. It breathes slowly.
    let breath = (g.now as f32 * 1.9).sin();
    if on > 0.01 {
        let [far, near] = [tones[2], tones[0]];
        g.glow(to.times(0.9), size * 0.28, size * 0.40, [far[0], far[1], far[2], on * seen * (0.50 + 0.07 * breath) * (1. - 0.6 * dimmed)]);
        let near: [f32; 3] = std::array::from_fn(|c| near[c] * 0.55 + 0.45);
        g.glow(to.times(0.985), size * 0.25, size * 0.10, [near[0], near[1], near[2], on * seen * (0.50 + 0.08 * breath) * (1. - 0.6 * dimmed)]);
    }
    g.shadow(rect(to.x + 0.1 * size, to.y + 0.2 * size, 0.8 * size, 0.84 * size), size * 0.22, size * 0.17, 0.45 * seen * (1. - 0.5 * on));
    match &picture {
        Some((tex, there)) => {
            if *there < 1. {
                g.tilted_rect(to.times(0.992), size * CORNER, [0.30, 0.31, 0.35, seen * (1. - there)], tilt);
            }
            g.picture(tex, to, Look { tint: white(seen * there), tilt, ..Default::default() });
        }
        None => {
            g.tilted_rect(to.times(0.992), size * CORNER, [0.30, 0.31, 0.35, seen], tilt);
            if pictures::missing(&link, Size::Card) {
                let letter = person.name.chars().next().map_or(String::new(), |c| c.to_uppercase().collect());
                g.text_at(&letter, to.cx(), to.cy() - 0.05 * size, font(150., 700).center().color(white(0.9 * seen)), size / LARGE, tilt, (to.cx(), to.cy()));
            }
        }
    }
    // The light on the glass comes from the upper left, and wanders with the picture.
    let light = (-0.45 - tilt.0 * 0.9 + 0.12 * breath * on, -0.7 - tilt.1 * 0.9);
    let shade = if person.locked { 0.6 } else { 0.26 * (1. - on) };
    g.lens(to.times(0.992), size * CORNER, light, 0.55 + 0.35 * on, shade, tilt, seen);

    let k = size / LARGE;
    let middle = (to.cx(), to.cy());
    let words = if editing { "Edit" } else if person.locked { "Not Available" } else if person.has_pin { "PIN" } else if current { "Watching Now" } else { "" };
    let ink = seen * (0.84 + 0.16 * on);
    let lower = if words.is_empty() { 0.335 } else { 0.275 };
    g.text_at(&person.name, to.cx(), to.cy() + lower * size, font(37., 700).center().within(300., 1).color(white(ink)), k.max(0.62), tilt, middle);
    if words.is_empty() {
        return;
    }
    let (k, y) = (k.max(0.70), to.cy() + 0.385 * size);
    let face = font(24., 600).center().color(white(0.84 * ink));
    let locked = person.has_pin && !editing && !person.locked;
    let wide = g.text_at(words, to.cx() + if locked { 13. * k } else { 0. }, y, face, k, tilt, middle);
    if locked {
        g.large_sign("lock", to.cx() - wide / 2. - 4. * k, y - 1., 23. * k, white(0.84 * ink));
    }
}

/// Where a PIN is typed: a capsule with four dots that runs down into the keys of a phone.
fn pad(tv: &mut Tv, g: &mut Gfx, shake: f32, there: f32) {
    let who = &tv.who;
    let new = who.pin.as_ref().is_some_and(|pin| pin.new) || (who.pin.is_none() && who.sheet.is_some());
    // First the capsule, then it runs.
    let out = who.pin.as_ref().is_some_and(|pin| since(pin.since) > Duration::from_millis(330)) && who.leaves.is_none();
    let open = g.spring("who open", 0, if out { 1. } else { 0. }, 1.55, if out { 0.78 } else { 1. });
    let seen = g.glide("who pad", 0, if who.pin.is_some() { 1. } else { 0. }, 3.) * there;
    if seen < 0.01 && who.pin.is_none() {
        return;
    }
    let (x, y) = (PAD.0 + shake, PAD.1 - 30. * (1. - seen));
    let typed = who.pin.as_ref().map_or(0, |pin| pin.typed.len());
    let wrong = who.pin.as_ref().and_then(|pin| pin.wrong).is_some_and(|when| since(when) < Duration::from_millis(1600) && typed == 0);
    let red = g.glide("who red", 0, if wrong { 1. } else { 0. }, 2.6);
    // Each number is swallowed: the capsule swells and settles.
    let before = g.glide("who typed", 0, typed as f32, 30.);
    if typed as f32 > before + 0.2 {
        g.push("who gulp", 0, 9.);
    }
    let gulp = g.spring("who gulp", 0, 0., 2.6, 0.6).clamp(-0.3, 1.2);
    if new {
        g.text("New PIN", W / 2., 300., font(60., 700).center().color(white(seen)));
        g.text("Four numbers", W / 2., 366., font(29., 500).center().color(white(0.62 * seen)));
    }
    g.look();
    g.drops(x, y, K, open, gulp, red, seen);
    for i in 0..4 {
        let full = g.spring("who dot", i, if typed > i { 1. } else { 0. }, 3.4, 0.5);
        let r = (4.9 + 1.4 * full) * K;
        let (cx, cy) = (x + (150. + (i as f32 - 1.5) * 26.) * K, y + 20. * K);
        // Hollow until they are filled.
        let ring = mix(WHITE, [1., 0.72, 0.70, 1.], red);
        g.large_sign("ring", cx, cy, r * 2.4, fade(ring, seen));
        let inside = r * full.clamp(0., 1.2);
        g.rect(rect(cx - inside, cy - inside, 2. * inside, 2. * inside), inside, fade(ring, seen * full.clamp(0., 1.)));
    }
    let shown = smooth((open - 0.45) / 0.45) * seen;
    if shown > 0.01 {
        let run = smooth((open - 0.10) / 0.86) * open.max(1.);
        let held = open.clamp(0., 1.);
        let key = who.pin.as_ref().filter(|_| !who.busy).map(|pin| pin.key);
        for i in 0..10usize {
            let (c, r) = if i == 9 { (0., 3.) } else { ((i % 3) as f32 - 1., (i / 3) as f32) };
            let fall = (open * (1. + (0.16 - 0.14 * f32::abs(c)) * (1. - held))).clamp(0., 1.3);
            let (cx, cy) = (x + (150. + c * 71. * run) * K, y + (20. + (72. + 69. * r) * fall) * K);
            let on = key == Some(i);
            let lit = g.spring("who key", i, if on { 1. } else { 0. }, 3.4, 0.75).clamp(0., 1.1);
            let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
            let half = 28. * K * (1. + 0.09 * lit - 0.07 * press);
            if lit > 0.02 {
                let to = rect(cx - half, cy - half, 2. * half, 2. * half);
                g.shadow(to.moved(0., 10. * lit), half, 40., 0.30 * lit * shown);
                g.rect(to, half, white(0.94 * lit.min(1.) * shown));
            }
            let ink = mix(WHITE, INK, lit.min(1.));
            let letters = ["", "ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ", ""][i];
            g.text(["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"][i], cx, cy - if i == 9 { 0. } else { 6. * K }, font(48., 500).center().color(fade(ink, shown)));
            g.text(letters, cx, cy + 14. * K, font(14.5, 700).center().color(fade(ink, 0.86 * shown)));
        }
        let lit = g.glide("who key", 10, if key == Some(10) { 1. } else { 0. }, 3.4);
        let (cx, cy) = (x + 221. * K, y + 299. * K);
        g.rect(rect(cx - 62., cy - 29., 124., 58.), 29., white(0.94 * lit * shown));
        g.text("Delete", cx, cy, font(26., 600).center().color(fade(mix(WHITE, INK, lit), shown * if typed > 0 || lit > 0.5 { 1. } else { 0.4 })));
    }
    if who.busy {
        busy(g, x + 234. * K + 56., y + 20. * K);
    } else if !who.error.is_empty() && !new {
        g.text(&who.error, x + 234. * K + 44., y + 20. * K, font(28., 500).color([1., 0.50, 0.47, seen]));
    }
}

/// A profile to be changed, or a new one.
fn sheet(tv: &mut Tv, g: &mut Gfx, there: f32, clear: f32) {
    let shown = g.spring("who sheet up", 0, if tv.who.sheet.is_some() { 1. } else { 0. }, 2.1, 0.86);
    let Some(sheet) = &tv.who.sheet else { return };
    g.rect(rect(0., 0., W, H), 0., black((0.46 + 0.20 * (1. - clear)) * there));
    let there = there * clear;
    if there < 0.02 {
        return;
    }
    g.look();
    let rows = sheet.rows();
    let tall = 520. + (rows.len() - 2) as f32 * 88.;
    let to = rect(460., (H - tall) / 2. + 60. * (1. - shown), 1000., tall);
    g.glass(to, Glass { menu: true, radius: 54., alpha: there, ..Default::default() });
    let title = if sheet.form.id.is_empty() { "New Profile" } else { "Edit Profile" };
    g.text(title, to.cx(), to.y + 62., font(40., 700).center().color(white(there)));
    let on = |row: usize, col: usize| sheet.row == row && sheet.col == col && sheet.letter.is_none() && tv.who.pin.is_none();
    for i in 0..12usize {
        let (row, col) = (i / 6, i % 6);
        let lit = g.spring("who picture", i, if on(row, col) { 1. } else { 0. }, 3.2, 0.7);
        let place = rect(to.x + 62. + col as f32 * 150., to.y + 118. + row as f32 * 150., 126., 126.).times(1. + 0.12 * lit);
        if lit > 0.02 {
            g.shadow(place.moved(0., 14. * lit), 32., 40., 0.4 * lit);
        }
        g.rect(place, 126. * CORNER, [0.3, 0.3, 0.34, there]);
        if let Some(link) = profiles::stremio_picture(i as i32)
            && let Some((tex, seen)) = pictures::get(g, &link, Size::Face)
        {
            g.picture(&tex, place, Look { radius: place.w * CORNER, tint: white(seen * there), shine: lit.max(0.), ..Default::default() });
        }
        if sheet.form.avatar == Some(i as i32) {
            let (x, y) = (place.x + place.w - 20., place.y + place.h - 20.);
            g.rect(rect(x - 20., y - 20., 40., 40.), 20., [0.04, 0.52, 1., there]);
            g.sign("tick", x, y, 26., white(there));
        }
    }
    let line = |row: usize| rect(to.x + 50., to.y + 432. + (row as f32 - 2.) * 88., to.w - 100., 76.);
    for (row, name) in rows.iter().enumerate().skip(2) {
        let at = line(row);
        if *name == ">" && there < 0.6 {
            continue;
        }
        if *name == ">" {
            let many = sheet.buttons().len();
            let wide = if many == 1 { 300. } else { 360. };
            for (col, words) in sheet.buttons().iter().enumerate() {
                let x = to.cx() - (many as f32 * (wide + 28.) - 28.) / 2. + col as f32 * (wide + 28.);
                let words = if tv.who.busy && col == 0 { "One Moment…" } else if col == 1 && sheet.sure { "Really Delete?" } else { words };
                crate::draw::button(g, 40 + col, rect(x, at.y + 18., wide, 76.), on(row, col), "", words);
            }
            continue;
        }
        let lit = g.spring("who line", row, if on(row, 0) { 1. } else { 0. }, 3.2, 0.8).clamp(0., 1.);
        g.rect(at.times(1. + 0.02 * lit), 22., mix(white(0.10 * there), white(0.96 * there), lit));
        let ink = fade(mix(WHITE, INK, lit), there);
        g.text(name, at.x + 32., at.cy(), font(30., 600).color(ink));
        let value = match *name {
            "Name" => sheet.form.name.clone(),
            "PIN" => if sheet.protected() { "On" } else { "Off" }.to_owned(),
            _ => if sheet.form.manages_addons { "Yes" } else { "No" }.to_owned(),
        };
        let typing = sheet.letter.is_some() && *name == "Name";
        let wide = g.text(&value, at.x + at.w - 32., at.cy(), font(30., 500).right().color(if typing { ink } else { fade(ink, 0.62) }));
        if typing || (*name == "Name" && wide < 1.) {
            g.rect(rect(at.x + at.w - 28., at.cy() - 20., 3., 40.), 1.5, fade(ink, 0.5 + 0.5 * (g.now as f32 * 6.).sin()));
        }
    }
    if !tv.who.error.is_empty() {
        g.text(&tv.who.error, W / 2., to.y + to.h + 40., font(28., 500).center().color([1., 0.50, 0.47, there]));
    }
    // Apple's keyboard for the remote, over the lower end.
    let typing = g.spring("who letters", 0, if sheet.letter.is_some() { 1. } else { 0. }, 2.4, 0.86);
    if typing > 0.01 {
        let at = sheet.letter.unwrap_or(0);
        g.look();
        let y = H + 70. - 180. * typing;
        letters(g, y, at, typing.clamp(0., 1.));
    }
}

fn letters(g: &mut Gfx, y: f32, on: usize, there: f32) {
    let many = LETTERS.chars().count();
    let (step, wide) = (45., 116.);
    let whole = many as f32 * step + 3. * wide;
    let from = W / 2. - whole / 2.;
    g.glass(rect(from - 30., y - 48., whole + 60., 96.), Glass { menu: true, radius: 48., alpha: there, ..Default::default() });
    let at = |i: usize| if i < many { (from + (i as f32 + 0.5) * step, 56.) } else { (from + many as f32 * step + (i - many) as f32 * wide + wide / 2., wide - 6.) };
    let (x, w) = at(on);
    let (x, w) = (g.spring("who letter x", 0, x, 3.4, 0.85), g.spring("who letter w", 0, w, 3.4, 0.85));
    g.rect(rect(x - w / 2., y - 33., w, 66.), 22., white(0.96 * there));
    for i in 0..many + 3 {
        let (cx, _) = at(i);
        let near = (1. - (cx - x).abs() / (w * 0.6)).clamp(0., 1.);
        let ink = fade(mix(white(0.9), INK, near), there);
        match LETTERS.chars().nth(i) {
            Some(letter) => g.text(&letter.to_string(), cx, y, font(32., 600).center().color(ink)),
            None => g.text(["space", "delete", "done"][i - many], cx, y, font(26., 600).center().color(ink)),
        };
    }
}

/// The way in, once each time the app starts: coloured light meets behind a play button, and it leads through it.
/// Whether it goes on.
pub fn opening(g: &mut Gfx, t: f32) -> bool {
    const LONG: f32 = 2.1;
    let t = t / LONG;
    if t >= 1. {
        return false;
    }
    g.moving = true;
    let part = |from: f32, to: f32| ((t - from) / (to - from)).clamp(0., 1.);
    let both = |x: f32| if x < 0.5 { 4. * x * x * x } else { 1. - (2. - 2. * x).powi(3) / 2. };
    let (meet, born) = (both(part(0., 0.56)), 1. - (1. - part(0.1, 0.5)).powi(3));
    let (through, gone) = (part(0.66, 1.).powi(3), part(0.78, 1.));
    g.rect(rect(0., 0., W, H), 0., [0.031, 0.031, 0.043, 1. - gone * gone]);
    let seen = (1. - (1. - part(0., 0.25)).powi(3)) * (1. - gone);
    for (tone, x, y, size) in [([0.18, 0.48, 1.], -0.62, -0.26, 1.7), ([1., 0.24, 0.55], 0.58, -0.34, 1.55), ([1., 0.60, 0.18], 0.3, 0.5, 1.5), ([0.12, 0.84, 0.77], -0.42, 0.46, 1.35)] {
        let away = 0.3 + 0.7 * (1. - meet) + through * 1.6;
        let half = H * size * (0.75 + 0.25 * meet + through * 1.4) * 0.36;
        let (cx, cy) = (W / 2. + H * x * away, H / 2. + H * y * away);
        let core = half * 0.1;
        g.glow(rect(cx - core, cy - core, 2. * core, 2. * core), core, half, [tone[0], tone[1], tone[2], 0.80 * seen]);
    }
    let grow = 0.72 + 0.28 * born + through * 11.;
    g.large_sign("play", W / 2. + 6. * grow, H / 2., H * 0.26 * grow, white(0.96 * born * (1. - part(0.8, 0.97))));
    true
}
