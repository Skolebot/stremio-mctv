//! What can be chosen, as Apple's own settings have it: on the left what it is about, on the right a list.

use crate::{
    app::{Tv, language},
    core, draw, env,
    friends::{self, Place},
    menu::{Entry, Grows, Is, values},
    play::sound_switches,
    rows_order,
};
use serde::{Deserialize, Serialize};
use tvkit::*;

/// The languages there are to choose from, by what add-ons call them.
const SPOKEN: [&str; 24] = [
    "eng", "dan", "jpn", "swe", "nor", "fin", "ice", "ger", "fre", "spa", "ita", "por", "dut", "pol", "cze", "hun", "rum", "gre", "tur", "rus", "ukr", "kor", "chi", "ara",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Set {
    pub glass: bool,
    /// Somebody chose to go on without an account: it isn't asked for at every start.
    pub alone: bool,
    /// Soft sounds when the remote moves.
    pub clicks: bool,
    /// Somebody chose it: it doesn't go off by itself any more.
    pub glass_chosen: bool,
    pub updates: bool,
    /// Play starts the best source by itself.
    pub best: bool,
    pub subs: String,
    /// A second language under the first, or nothing.
    pub subs2: String,
    pub audio: String,
    /// Of subtitles; 1 is usual.
    pub size: f32,
    pub trailers: bool,
    /// The next episode's card.
    pub card: bool,
    /// Not asked for: this box turned out to have no chip for AV1.
    pub av1_last: bool,
    /// "Skip Intro" and the like. TheIntroDB is asked for the times.
    pub skips: bool,
    /// "Are you still watching?"
    pub awake: bool,
    /// The television runs as fast as the film.
    pub rate: bool,
    pub voices: bool,
    pub night: bool,
    pub fillers: bool,
    /// Wikipedia is asked who somebody is.
    pub people: bool,
    /// Another source is asked when the first is slow.
    pub race: bool,
    /// Subtitles are put right by the film's own.
    pub fit: bool,
    /// Subtitles for a moment after somebody skipped back.
    pub again: bool,
}

impl Default for Set {
    fn default() -> Self {
        Self {
            glass: true,
            alone: false,
            clicks: true,
            glass_chosen: false,
            updates: true,
            best: true,
            subs: String::new(),
            subs2: String::new(),
            audio: String::new(),
            size: 1.,
            trailers: true,
            card: true,
            av1_last: false,
            skips: true,
            awake: true,
            rate: true,
            voices: false,
            night: false,
            fillers: true,
            people: true,
            race: true,
            fit: true,
            again: true,
        }
    }
}

impl Set {
    pub fn kept() -> Self {
        std::fs::read(env::home().join("settings.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn keep(&self) {
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = env::write_whole(&env::home().join("settings.json"), &bytes);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Part {
    #[default]
    All,
    Playing,
    Words,
    Home,
    Friends,
    Look,
    About,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::All => "Settings",
            Self::Playing => "Playback",
            Self::Words => "Subtitles and Audio",
            Self::Home => "Home",
            Self::Friends => "Friends",
            Self::Look => "Appearance",
            Self::About => "About",
        }
    }
    fn sign(self) -> &'static str {
        match self {
            Self::All => "gear",
            Self::Playing => "play",
            Self::Words => "words",
            Self::Home => "home",
            Self::Friends => "friends",
            Self::Look => "glass",
            Self::About => "info",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Self::All => "",
            Self::About => "Version and updates.",
            Self::Playing => "Sources, what plays next, and trailers.",
            Self::Words => "Languages, size, timing and clearer dialogue.",
            Self::Home => "Choose which rows appear on Home, and in what order. It’s saved in your Stremio account.",
            Self::Friends => "See what your friends thought, from Trakt and Letterboxd.",
            Self::Look => "Glass, spoilers, filler marks and cast photos.",
        }
    }
}

#[derive(Default)]
pub struct Pane {
    pub part: Part,
    pub at: usize,
    /// Where one was in the list of all.
    before: usize,
}

impl Tv {
    /// Which subtitles come on by themselves. Not chosen here yet: what the account says.
    pub fn words_language(&self) -> String {
        match self.set.subs.as_str() {
            "off" => String::new(),
            "" => core::read(|tv| tv.ctx.profile.settings.subtitles_language.clone()).flatten().unwrap_or_default(),
            chosen => chosen.to_owned(),
        }
    }

    pub fn settings_rows(&self) -> Vec<Entry> {
        let on = |words: &str, is: bool, flip: fn(&mut Set)| {
            Entry::new(words, move |tv, _| {
                flip(&mut tv.set);
                tv.set.keep();
            })
            .is(Is::Switch(is))
        };
        let set = &self.set;
        match self.pane.part {
            Part::All => {
                let mut rows: Vec<Entry> = [Part::Playing, Part::Words, Part::Home, Part::Friends, Part::Look, Part::About]
                    .into_iter()
                    .map(|part| Entry::new(part.name(), move |tv, _| tv.open_part(part)).sign(part.sign()).is(Is::Go).hint(part.hint()))
                    .collect();
                let account = self.account();
                rows.push(if core::signed_in() {
                    Entry::new("Sign Out", |tv, _| tv.ask_out()).sign("person").hint(format!("Signed in as {account}. Your library stays in your account."))
                } else {
                    Entry::new("Sign In", |tv, _| tv.sign_in()).sign("person").hint("Get your library and add-ons from your Stremio account.")
                });
                rows
            }
            Part::Playing => vec![
                on("Play Best Source Automatically", set.best, |set| set.best = !set.best).hint("Play starts the best source that’s ready. When off, you choose a source each time."),
                on("Switch When a Source Is Slow", set.race, |set| set.race = !set.race).hint("If a source takes too long to start, the next one is tried too. Whichever is ready first plays."),
                on("Match Frame Rate", set.rate, |set| set.rate = !set.rate).hint("Switches the TV to the video’s own frame rate for smoother motion. The screen may go black for a moment."),
                on("Play Next Episode Automatically", set.card, |set| set.card = !set.card).hint("The next episode is offered during the credits and starts after a few seconds. Press Back to stay."),
                on("Skip Intro Button", set.skips, |set| set.skips = !set.skips).hint("Skips intros, recaps and credits with one press. The times come from the video itself and from theintrodb.org."),
                on("Ask If Still Watching", set.awake, |set| set.awake = !set.awake).hint("After three episodes in a row without the remote, playback waits for you."),
                on("Autoplay Trailers", set.trailers, |set| set.trailers = !set.trailers).hint("Trailers play silently behind the artwork after a few seconds. They come from YouTube."),
            ],
            Part::Words => {
                let words = self.words_language();
                let none = |code: &str, empty: &str| if code.is_empty() { empty.to_owned() } else { language(code) };
                let mut rows = vec![
                    Entry::new("Subtitles", |tv, _| tv.choose_language("Subtitles", "Off", |tv| tv.words_language(), |set, code| set.subs = if code.is_empty() { "off" } else { code }.to_owned()))
                        .value(none(&words, "Off"))
                        .is(Is::Go)
                        .hint("The language that turns on automatically. What you choose for a show is remembered."),
                    Entry::new("Second Language", |tv, _| tv.choose_language("Second Language", "Off", |tv| tv.set.subs2.clone(), |set, code| set.subs2 = code.to_owned()))
                        .value(none(&set.subs2, "Off"))
                        .is(Is::Go)
                        .hint("Shows two languages at once, the second one smaller. Good for learning."),
                    Entry::new("Size", |tv, by| tv.size_words(if by < 0 { -1 } else { 1 })).value(format!("{:.0}%", set.size * 100.)).is(Is::Turn).hint("How large subtitles are."),
                    on("Sync Subtitles", set.fit, |set| set.fit = !set.fit).hint("Subtitles from add-ons are compared with the ones in the video and moved into place."),
                    on("Subtitles When Skipping Back", set.again, |set| set.again = !set.again).hint("Missed a line? Skip back, and subtitles show until you’re back where you were."),
                    Entry::new("Audio Language", |tv, _| tv.choose_language("Audio Language", "Original", |tv| tv.set.audio.clone(), |set, code| set.audio = code.to_owned()))
                        .value(none(&set.audio, "Original"))
                        .is(Is::Go)
                        .hint("The audio track a video starts with when it has several."),
                ];
                rows.extend(sound_switches(self).into_iter().map(|row| row.sign("")));
                rows
            }
            Part::Home => {
                let list = core::read(|tv| rows_order::list(&tv.board, &tv.ctx.profile.addons)).unwrap_or_default();
                list.iter()
                    .enumerate()
                    .filter(|(_, one)| !one.live)
                    .map(|(place, one)| {
                        let name = one.title.clone().unwrap_or_else(|| one.name.clone());
                        Entry::new(name, move |tv, _| tv.row_menu(place)).value(if one.hidden { "Hidden" } else { "" }).is(Is::Go).hint(format!("From {}. Press OK to move, hide or rename it.", one.addon))
                    })
                    .collect()
            }
            Part::Friends => {
                let own = friends::own();
                let name = |name: &str| if name.is_empty() { "Not Linked".to_owned() } else { name.to_owned() };
                let mut rows = Vec::new();
                if friends::has_trakt() {
                    let was = own.trakt.clone();
                    rows.push(
                        Entry::new("Trakt", move |tv, _| tv.type_words("Trakt Username", "People you follow there are found automatically. Your profile must be public. Leave empty to unlink.", &was, |_, words| friends::be(Place::Trakt, &words)))
                            .value(name(&own.trakt))
                            .is(Is::Go)
                            .hint("Your ratings appear for the other profiles. Ratings from people you follow appear for you."),
                    );
                }
                let was = own.letterboxd.clone();
                rows.push(
                    Entry::new("Letterboxd", move |tv, _| tv.type_words("Letterboxd Username", "Leave empty to unlink.", &was, |_, words| friends::be(Place::Letterboxd, &words)))
                        .value(name(&own.letterboxd))
                        .is(Is::Go)
                        .hint("Your ratings and reviews appear for the other profiles on this account."),
                );
                rows.push(
                    Entry::new("Add Letterboxd Friend", |tv, _| tv.type_words("Friend’s Letterboxd Username", "As shown in the address of their page.", "", |_, words| friends::follow(&words)))
                        .sign("plus")
                        .is(Is::Go)
                        .hint("Letterboxd doesn’t share who you follow, so add friends here."),
                );
                for friend in &own.follows {
                    let other = friend.clone();
                    rows.push(
                        Entry::new(friend.clone(), move |tv, _| {
                            let other = other.clone();
                            tv.open_menu("", draw::spot(), Grows::Beside, move |_| {
                                let other = other.clone();
                                vec![Entry::new("Remove", move |_, _| friends::unfollow(&other)).sign("bin")]
                            });
                        })
                        .value("Letterboxd")
                        .is(Is::Go)
                        .hint("Press OK to remove."),
                    );
                }
                rows.push(Entry::new("Show on Home", |_, _| friends::show(friends::own().away)).is(Is::Switch(!own.away)).hint("Shows the row “Your Friends Liked” on Home."));
                rows
            }
            Part::Look => vec![
                on("Liquid Glass", set.glass, |set| (set.glass, set.glass_chosen) = (!set.glass, true)).hint("Glass that bends what’s behind it. Turn it off for a simpler look that’s easier on the device."),
                on("Navigation Clicks", set.clicks, |set| set.clicks = !set.clicks).hint("Soft sounds as you move around. They’re silent while something plays, and when system sounds are off in Android’s settings."),
                on("Mark Filler Episodes", set.fillers, |set| set.fillers = !set.fillers).hint("Adds a small mark to anime episodes that aren’t in the manga. Nothing is skipped. Data from animefillerlist.com."),
                {
                    // (Stremio's own setting: it holds for every app of the account.)
                    let hides = core::read(|tv| tv.ctx.profile.settings.hide_spoilers).unwrap_or(false);
                    Entry::new("Hide Spoilers", move |_, _| {
                        if let Some(mut settings) = core::read(|tv| tv.ctx.profile.settings.clone()) {
                            settings.hide_spoilers = !hides;
                            core::set(settings);
                        }
                    })
                    .is(Is::Switch(hides))
                    .hint("Blurs pictures and leaves out descriptions of episodes you haven’t watched. Saved in your Stremio account.")
                },
                on("Cast Photos", set.people, |set| set.people = !set.people).hint("Shows photos of the cast, and people in Search. Uses Wikipedia."),
            ],
            Part::About => vec![
                on("Check for Updates", set.updates, |set| set.updates = !set.updates).hint("Checks GitHub now and then and shows new versions in the sidebar."),
                Entry::new("Version", |_, _| {}).value(env!("CARGO_PKG_VERSION")).hint("Stremio TV isn’t made by Stremio. It’s free and open source: github.com/Skolebot/stremio-mctv."),
            ],
        }
    }

    fn open_part(&mut self, part: Part) {
        self.pane = Pane { part, at: 0, before: self.pane.at };
    }

    fn choose_language(&mut self, title: &str, none: &'static str, is: fn(&Tv) -> String, set: fn(&mut Set, &str)) {
        self.open_menu(title, draw::spot(), Grows::Beside, move |tv| {
            let now = is(tv);
            let one = |code: &'static str, name: String, on: bool| {
                Entry::new(name, move |tv, _| {
                    set(&mut tv.set, code);
                    tv.set.keep();
                })
                .is(Is::Chosen(on))
            };
            let same = |code: &str| crate::app::short(code) == crate::app::short(&now);
            std::iter::once(one("", none.to_owned(), now.is_empty())).chain(SPOKEN.into_iter().map(|code| one(code, language(code), !now.is_empty() && same(code)))).collect()
        });
    }

    fn ask_out(&mut self) {
        self.open_menu("Sign Out?", draw::spot(), Grows::Beside, |_| {
            vec![
                Entry::new("Cancel", |_, _| {}),
                Entry::new("Sign Out", |tv, _| {
                    core::sign_out();
                    tv.say("You’re signed out");
                })
                .sign("person"),
            ]
        });
    }

    /// What can be done with a row of Home.
    fn row_menu(&mut self, place: usize) {
        self.open_menu("", draw::spot(), Grows::Beside, move |_| {
            let list = core::read(|tv| rows_order::list(&tv.board, &tv.ctx.profile.addons)).unwrap_or_default();
            let Some(one) = list.get(place) else { return vec![] };
            let last = !list[place + 1..].iter().any(|one| !one.live);
            let first = !list[..place].iter().any(|one| !one.live);
            let change = |with: fn(&mut Vec<rows_order::One>, usize) -> usize| {
                move |tv: &mut Tv, _: i32| {
                    let mut list = core::read(|tv| rows_order::list(&tv.board, &tv.ctx.profile.addons)).unwrap_or_default();
                    if place >= list.len() {
                        return;
                    }
                    let to = with(&mut list, place);
                    tv.pane.at = list[..to].iter().filter(|one| !one.live).count();
                    let addons = core::read(|tv| tv.ctx.profile.addons.clone()).unwrap_or_default();
                    rows_order::change(list, &addons);
                }
            };
            let mut rows = Vec::new();
            if !first {
                rows.push(Entry::new("Move Up", change(|list, at| { let to = list[..at].iter().rposition(|one| !one.live); moved(list, at, to) })).sign("up"));
                rows.push(Entry::new("Move to Top", change(|list, at| moved(list, at, Some(0)))).sign("up"));
            }
            if !last {
                rows.push(Entry::new("Move Down", change(|list, at| { let to = list[at + 1..].iter().position(|one| !one.live).map(|place| at + 1 + place); moved(list, at, to) })).sign("down"));
            }
            rows.push(Entry::new(if one.hidden { "Show" } else { "Hide" }, change(|list, at| { list[at].hidden = !list[at].hidden; at })).sign(if one.hidden { "eye" } else { "hidden" }));
            let (name, own) = (one.title.clone().unwrap_or_else(|| one.name.clone()), one.name.clone());
            rows.push(
                Entry::new("Rename", move |tv, _| {
                    let own = own.clone();
                    tv.type_words("Row Name", &format!("Leave empty to use “{own}” again."), &name, move |_, words| {
                        let mut list = core::read(|tv| rows_order::list(&tv.board, &tv.ctx.profile.addons)).unwrap_or_default();
                        if let Some(one) = list.get_mut(place) {
                            one.title = (!words.is_empty() && words != own).then(|| capital(&words));
                            let addons = core::read(|tv| tv.ctx.profile.addons.clone()).unwrap_or_default();
                            rows_order::change(list, &addons);
                        }
                    });
                })
                .sign("pencil"),
            );
            rows
        });
    }

    pub fn press_settings(&mut self, key: &str) {
        let rows = self.settings_rows();
        let last = rows.len().saturating_sub(1);
        self.pane.at = self.pane.at.min(last);
        let at = self.pane.at;
        let row = rows.get(at);
        match key {
            "down" => self.pane.at = (at + 1).min(last),
            "up" if at > 0 => self.pane.at = at - 1,
            "left" if row.is_some_and(|row| row.is == Is::Turn) => (rows[at].act)(self, -1),
            "right" if row.is_some_and(|row| row.is == Is::Turn) => (rows[at].act)(self, 1),
            "ok" | "right" if row.is_some_and(|row| key == "ok" || row.is == Is::Go) => (rows[at].act)(self, 0),
            "back" | "left" if self.pane.part != Part::All => self.pane = Pane { at: self.pane.before, ..Pane::default() },
            "up" | "back" | "left" => self.open_side(),
            _ => {}
        }
    }
}

/// The remote's keyboard has only small letters.
/// Another place for a row; over the channels, which are in the list but not on this Home.
fn moved(list: &mut Vec<rows_order::One>, at: usize, to: Option<usize>) -> usize {
    let to = to.unwrap_or(at);
    let one = list.remove(at);
    list.insert(to, one);
    to
}

fn capital(words: &str) -> String {
    words.split(' ').map(|word| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    g.gradient(rect(0., 0., W, H), 0., [0.10, 0.11, 0.14, 1.], [0.03, 0.03, 0.04, 1.], (0., 1.));
    let part = tv.pane.part;
    // One list goes as the other comes.
    thread_local!(static LAST: std::cell::Cell<Part> = const { std::cell::Cell::new(Part::All) });
    if LAST.replace(part) != part {
        g.put("pane", 0, 0.);
    }
    let come = g.glide("pane", 0, 1., 2.4);
    let aside = (1. - come) * if part == Part::All { -70. } else { 70. };
    let rows = tv.settings_rows();
    let at = tv.pane.at.min(rows.len().saturating_sub(1));
    // Left what it is about, right the list, as in Apple's.
    let row = rows.get(at);
    let sign = if part == Part::All { row.map_or("gear", |row| row.sign) } else { part.sign() };
    let (x, y) = (500., 430.);
    g.glow(rect(x - 130., y - 130., 260., 260.), 130., 150., [0.34, 0.45, 0.95, 0.10 * come]);
    g.large_sign(sign, x, y, 210., white(0.92 * come));
    // (In the list of all it's named after the one that is looked at.)
    let name = if part == Part::All { row.map_or("Settings", |row| row.words.as_str()) } else { part.name() };
    g.text(name, x, 620., font(48., 700).center().within(720., 1).color(white(come)));
    if let Some(hint) = row.map(|row| row.hint.as_str()) {
        g.text(hint, x, 684., font(26., 500).center().within(600., 5).color(white(0.62 * come)));
    }
    if rows.is_empty() {
        g.text("Nothing here yet", 1355., 540., font(31., 600).center().color(white(0.5)));
        return;
    }
    let step = 96.;
    let shown = 9.5f32;
    let many = rows.len() as f32;
    let whole = (many * step).min(shown * step);
    let top = ((H - whole) / 2. + 8.).max(76.);
    let slide = g.glide("settings slide", part as usize, ((at as f32 + 0.5) * step - whole / 2.).clamp(0., (many * step - whole).max(0.)), 2.4);
    let press = g.glide("press", 0, 0., 5.);
    let arrows = rows.iter().any(|row| matches!(row.is, Is::Go | Is::Turn));
    for (i, row) in rows.iter().enumerate() {
        let y = top + i as f32 * step - slide;
        if !(-step..H + 20.).contains(&y) {
            continue;
        }
        let on = at == i && tv.side.is_none() && tv.menu.is_none() && tv.typing.is_none();
        let lit = g.spring("setting", i ^ ((part as usize) << 8), if on { 1. } else { 0. }, 3.4, 0.82);
        let here = if on { 1. } else { 0. };
        let to = rect(930. + aside, y, 850., step - 14.).times(1. + 0.022 * lit - 0.02 * press * here);
        if on {
            draw::set_spot(to);
        }
        // (What scrolls out of the list goes softly.)
        let edge = ((y - 20.) / 40.).clamp(0., 1.) * ((H - 20. - y - step) / 40. + 1.).clamp(0., 1.);
        let alpha = come * edge;
        if lit > 0.02 {
            g.shadow(to.moved(0., 10. * lit), 24., 44., 0.3 * lit * alpha);
        }
        g.rect(to, 24., fade(mix(white(0.10), white(0.96), lit.clamp(0., 1.)), alpha));
        let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), alpha);
        let mut x = to.x + 34.;
        if !row.sign.is_empty() {
            g.sign(row.sign, x + 16., to.cy(), 34., ink);
            x += 58.;
        }
        g.text(&row.words, x, to.cy(), font(31., 600).within(540., 1).color(ink));
        values(g, row, to.x + to.w - 32., to.cy(), lit.clamp(0., 1.), ink, arrows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_before_still_counts() {
        let old: Set = serde_json::from_str(r#"{"glass":false,"updates":true,"best":true,"subs":"dan","audio":""}"#).unwrap();
        assert_eq!(old, Set { glass: false, subs: "dan".into(), ..Set::default() });
        assert_eq!(capital("films we love"), "Films We Love");
    }
}
