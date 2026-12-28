//! A film plays: the line, the buttons over it, what comes after it.

use crate::{
    app::{Item, Page, Tab, Tv, clock, goes_on_with, language, left, later, share, short},
    chapters::{self, Chapter},
    core::{self, StremioField as Field},
    draw::{self, SIDE, busy, button, face, on_film, title},
    env,
    lists::One,
    menu::{Entry, Grows, Is},
    online,
    peeks::Peeks,
    pictures::{self, Size},
    player::{self, Order, Said, Track},
    player_habits as habits, subs, subtitle_match, theintrodb,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};
use stremio_core::{
    constants::SUBTITLES_RESOURCE_NAME,
    models::{common::Loadable, player::Selected},
    runtime::msg::{Action, ActionLoad, ActionPlayer},
    types::addon::ResourcePath,
};
use tvkit::*;

const DEVICE: &str = "shield";
const HIDE_AFTER: Duration = Duration::from_secs(4);
/// Paused and nobody there: the film's own page comes over it.
const RESTS_AFTER: Duration = Duration::from_secs(8);
/// So far up subtitles go for the buttons, and further for what is under the line.
const MAKE_ROOM: u32 = 278;
const ROOM_FOR_PANEL: u32 = 230;
/// Nobody moves the knob any more: the film goes there.
const SETTLES: Duration = Duration::from_millis(480);
/// A source that isn't there after this gets company.
const SLOW: Duration = Duration::from_secs(8);
/// The next episode's card stays for so long before it goes on by itself.
const CARD: f32 = 12.;
/// Without a word about where the credits are: so long before the end.
const NEAR_END: u64 = 25_000;
/// So long before its card comes, the next one's sources are asked for.
const ASKS_BEFORE: u64 = 75_000;
/// The word that something can be skipped goes away after this.
const PILL: Duration = Duration::from_secs(14);
const SPEEDS: [f32; 6] = [0.75, 1., 1.25, 1.5, 1.75, 2.];

/// Where the remote is while a film plays.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum At {
    #[default]
    Line,
    /// Subtitles, sound, more, the next one.
    Sign(usize),
    /// Under the line.
    Tab(usize),
    /// In what a tab shows.
    Panel(usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Sign {
    Words,
    Sound,
    More,
    Next,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Panel {
    Info,
    Episodes,
    Chapters,
    /// Who plays in it.
    Cast,
    /// What else is being watched.
    Going,
    Channels,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Skips {
    Intro,
    Recap,
    Credits,
    Preview,
}

/// Something in the film that one may not want to see again.
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    what: Skips,
    from: u64,
    to: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Sleep {
    #[default]
    Off,
    /// When this one is over.
    End,
    At(Instant, u32),
}

/// What comes after this one.
#[derive(Clone, Debug, Default)]
struct Next {
    title: String,
    line: String,
    picture: String,
}

pub struct Play {
    pub paused: bool,
    pub waiting: bool,
    /// It broke off, and somebody is finding out whether that's the source or the internet.
    wonders: bool,
    /// It's the internet: the film waits for it.
    cut_off: bool,
    pub shown: bool,
    at: At,
    panel: Option<Panel>,
    ms: u64,
    pub len: u64,
    ready: u64,
    when: Instant,
    told: Instant,
    began: Instant,
    speed: f32,
    fast: bool,
    /// The remote was touched last.
    pub touched: Instant,
    /// The film's page lay over it, and somebody has just come back.
    woke: bool,
    line: String,
    /// "4K", "HDR10" and so on.
    marks: Vec<String>,
    pub live: bool,

    next: Option<Next>,
    /// What comes after it from a playlist.
    pub queue: VecDeque<One>,
    /// What else is being watched.
    others: Vec<Item>,
    card: Option<Instant>,
    card_gone: bool,
    /// The sources of what comes next are asked for already.
    asked_next: bool,
    /// "Are you still watching?", and which answer the remote is on.
    asking: Option<usize>,
    sleep: Sleep,

    audio: Vec<Track>,
    text: Vec<Track>,
    /// From add-ons: the language, from whom, the link.
    outer: Vec<(String, String, String)>,
    cues: Vec<subs::Cue>,
    cues_from: String,
    second: Vec<subs::Cue>,
    second_from: String,
    chose_words: bool,
    /// So many milliseconds later than they are.
    late: i64,
    /// Skipped back without subtitles: they are there until the film is here again.
    missed: Option<(u64, u64)>,

    /// Where the knob is while it is moved, and where the film was before that.
    to: Option<u64>,
    origin: Option<u64>,
    /// How long left or right has been down.
    since: Option<Instant>,
    follows: bool,
    pub peeks: Peeks,
    chapters: Vec<Chapter>,
    segments: Vec<Segment>,
    asked_segments: bool,
    /// Those that were skipped or put away, and since when the one that is on now is offered.
    passed: HashSet<(Skips, u64)>,
    offered: Option<((Skips, u64), Instant)>,
    /// What the player was told last about the pictures for the glass.
    frames: (bool, u32),
    /// The sound goes to the receiver as it is: held down, it can't go faster at once.
    direct: bool,
    /// A slow source was given up already.
    raced: bool,
    /// It begins before the place where it was left.
    back: bool,
}

impl Default for Play {
    fn default() -> Self {
        let now = now();
        Self {
            paused: false,
            waiting: false,
            wonders: false,
            cut_off: false,
            shown: false,
            at: At::Line,
            panel: None,
            ms: 0,
            len: 0,
            ready: 0,
            when: now,
            told: now,
            began: now,
            speed: 1.,
            fast: false,
            touched: now,
            woke: false,
            line: String::new(),
            marks: vec![],
            live: false,
            next: None,
            queue: VecDeque::new(),
            others: vec![],
            card: None,
            card_gone: false,
            asked_next: false,
            asking: None,
            sleep: Sleep::Off,
            audio: vec![],
            text: vec![],
            outer: vec![],
            cues: vec![],
            cues_from: String::new(),
            second: vec![],
            second_from: String::new(),
            chose_words: false,
            late: 0,
            missed: None,
            to: None,
            origin: None,
            since: None,
            follows: false,
            peeks: Peeks::default(),
            chapters: vec![],
            segments: vec![],
            asked_segments: false,
            passed: HashSet::new(),
            offered: None,
            frames: (false, 0),
            direct: false,
            raced: false,
            back: false,
        }
    }
}

impl Play {
    pub fn clock(&self) -> u64 {
        if self.paused || self.waiting {
            return self.ms;
        }
        self.ms + (tvkit::since(self.when).as_secs_f32() * 1000. * self.speed) as u64
    }

    /// Nobody was there, and the film's page lies over it.
    fn rests(&self) -> bool {
        self.paused && !self.waiting && self.asking.is_none() && self.len > 0 && self.to.is_none() && since(self.touched) > RESTS_AFTER
    }

    /// Somebody is there again. (Asked before that is written down.)
    pub fn wake(&mut self) {
        self.woke = self.rests();
        self.touched = now();
    }

    /// Another channel is on its way.
    pub fn for_channel() -> Self {
        Self { waiting: true, live: true, ..Self::default() }
    }

    /// What is said now, from an add-on's subtitles.
    fn words_now(&self) -> (String, String) {
        let at = self.clock().saturating_add_signed(-self.late);
        (subs::at(&self.cues, at), subs::at(&self.second, at))
    }

    /// How long until other words are said.
    fn next_words(&self) -> Option<Duration> {
        let at = self.clock().saturating_add_signed(-self.late);
        let next = [&self.cues, &self.second].into_iter().filter_map(|cues| subs::next_change(cues, at)).min()?;
        Some(Duration::from_millis(((next - at) as f32 / self.speed.max(0.1)) as u64 + 4))
    }

    fn segment(&self) -> Option<&Segment> {
        let at = self.clock();
        self.segments.iter().find(|segment| at >= segment.from && at + 1500 < segment.to)
    }

    /// Where the credits begin, if anybody has said so.
    fn credits(&self) -> Option<u64> {
        self.segments.iter().find(|segment| segment.what == Skips::Credits && segment.from > self.len * 6 / 10).map(|segment| segment.from)
    }
}

impl Tv {
    /// The film that is chosen begins, from this source.
    pub fn start(&mut self, place: usize) {
        let Some(source) = self.sources.get(place) else { return };
        let url = source.url.clone();
        let live = is_live(&self.film.kind);
        let selected = Selected {
            stream: source.stream.clone(),
            stream_request: Some(source.request.clone()),
            meta_request: self.film.base.clone(),
            subtitles_path: Some(ResourcePath::without_extra(SUBTITLES_RESOURCE_NAME, &self.film.kind, &self.film.video)),
        };
        let headers = source.stream.behavior_hints.proxy_headers.as_ref().map(|headers| headers.request.clone()).unwrap_or_default();
        self.last_group = source.stream.behavior_hints.binge_group.clone().map(|group| (source.request.base.to_string(), group));
        let marks = [source.badges.resolution.clone(), source.badges.quality.clone()].into_iter().filter(|word| !word.is_empty()).collect();
        tracing::info!(from = env::hidden(&url), at = self.film.at, live, "playing");
        self.trailer_gone();
        self.tried.insert(url.clone());
        self.playing = Some(place);
        let spot = draw::spot();
        if self.page != Page::Playing {
            self.from = (spot.cx(), spot.cy());
        }
        self.page = Page::Playing;
        self.menu = None;
        self.reader = None;
        self.out = false;
        // (What was chosen for this evening stays: the list, when to sleep.)
        let before = std::mem::take(&mut self.play);
        self.play = Play { waiting: true, ms: self.film.at, live, marks, queue: before.queue, sleep: before.sleep, raced: before.raced, ..Play::default() };
        // (From its beginning again: that is told as well, or the account would keep where it was before.)
        let left = core::read(|tv| tv.ctx.library.items.get(&self.film.id).filter(|item| item.state.video_id.as_deref() == Some(&self.film.video)).map(|item| item.state.time_offset)).flatten();
        self.play.back = left.is_some_and(|left| left > self.film.at + 5000);
        self.play.line = self.film.part_now().map(|part| format!("S{}, E{} · {}", part.season, part.episode, part.title)).unwrap_or_default();
        core::act(Some(Field::Player), Action::Load(ActionLoad::Player(Box::new(selected))));
        // What was chosen for this show the last time.
        let habit = habits::of(&self.film.id).unwrap_or_default();
        let audio = habit.audio.unwrap_or_else(|| self.set.audio.clone());
        let text = habit.subtitles.unwrap_or_else(|| self.words_language());
        subtitle_match::begin();
        player::tell(Order::Load {
            url: url.clone(),
            headers: headers.clone(),
            at: if live { 0 } else { self.film.at },
            audio: short(&audio).to_owned(),
            text: short(&text).to_owned(),
            live,
            rate: self.set.rate,
            voices: self.set.voices,
            night: self.set.night,
        });
        player::tell(Order::Words { late: 0, size: self.set.size });
        if live {
            self.come_out();
        } else {
            self.peeks_begin(url, headers);
        }
        after("slow", SLOW, move |tv: &mut Self| tv.company(place));
    }

    /// It takes long: the next one like it is asked as well, and whichever is there first plays.
    fn company(&mut self, place: usize) {
        // (Once: where all are slow, going from one to the next would only take longer.)
        if self.play.raced || self.page != Page::Playing || self.playing != Some(place) || self.play.len > 0 || !self.play.waiting || !self.set.race {
            return;
        }
        let Some((next, link)) = self.sources.iter().enumerate().find(|(_, source)| source.good && !self.tried.contains(&source.url)).map(|(place, source)| (place, source.url.clone())) else { return };
        tracing::info!("the source is slow: the next one is asked as well");
        env::spawn(async move {
            let there = crate::peeks::led_to(&link, &HashMap::new()).await.is_some();
            later(move |tv| {
                let still = tv.page == Page::Playing && tv.playing == Some(place) && tv.play.len == 0 && tv.play.waiting;
                if there && still && tv.sources.get(next).is_some_and(|source| source.url == link) {
                    tracing::info!("the next source was there first");
                    tv.say("Switched to a faster source");
                    tv.play.raced = true;
                    tv.start(next);
                }
            });
        });
    }

    pub fn stop(&mut self) {
        self.not_now();
        player::tell(Order::Stop);
        core::act(Some(Field::Player), Action::Unload);
        cancel("hold");
        cancel("slow");
        cancel("settle");
        self.playing = None;
        self.film.at = if self.play.live { 0 } else { self.play.clock() };
        self.page = if self.play.live { Page::Rows } else { Page::Title };
        self.play.shown = false;
        self.play.queue.clear();
        self.play.sleep = Sleep::Off;
        self.play.frames = (false, 0);
        self.play.raced = false;
        self.film.picked = false;
        self.menu = None;
        self.copy = None;
        if self.play.live { self.fill() } else { self.fill_film() }
    }

    // ------------------------------------------------------------ with every picture

    /// The buttons go by themselves; the next one's card comes; it is time to sleep.
    fn tick(&mut self) {
        self.said_again();
        let skips = self.set.skips;
        let play = &mut self.play;
        if play.shown && !play.paused && self.menu.is_none() && play.panel.is_none() && play.to.is_none() && since(play.touched) > HIDE_AFTER {
            self.show_buttons(false);
        }
        let play = &mut self.play;
        if let Sleep::At(when, _) = play.sleep
            && now() >= when
        {
            play.sleep = Sleep::Off;
            if !play.paused {
                self.pause(true);
                self.say("Paused by the sleep timer. Good night!");
            }
        }
        let play = &mut self.play;
        // Something that can be skipped begins, or is over.
        let on = play.segment().filter(|segment| skips && !(segment.what == Skips::Credits && play.next.is_some())).map(|segment| (segment.what, segment.from)).filter(|on| !play.passed.contains(on));
        match (on, play.offered) {
            (Some(on), Some((before, since))) if on == before => {
                if tvkit::since(since) > PILL && !play.shown {
                    play.passed.insert(on);
                    play.offered = None;
                }
            }
            (Some(on), _) => play.offered = Some((on, now())),
            (None, _) => play.offered = None,
        }
        // The next one.
        let at = play.clock();
        let from = play.credits().unwrap_or(play.len.saturating_sub(NEAR_END));
        if !play.asked_next && play.next.is_some() && self.set.card && self.set.best && play.len > 120_000 && at + ASKS_BEFORE >= from && play.to.is_none() && !play.waiting {
            play.asked_next = true;
            self.ask_for_next();
        }
        let play = &mut self.play;
        let near = play.next.is_some() && self.set.card && play.sleep != Sleep::End && play.len > 120_000 && at >= from && play.to.is_none() && !play.waiting;
        if !near {
            if at + 5000 < from {
                play.card_gone = false;
            }
            play.card = None;
        } else if !play.card_gone && play.asking.is_none() {
            let since = *play.card.get_or_insert_with(now);
            // (Where nobody knows where the credits are, nothing of the film is cut off.)
            if play.credits().is_some() && !play.paused && tvkit::since(since).as_secs_f32() > CARD {
                self.goes_on();
            }
        }
        self.mind_frames();
    }

    /// Small copies of the film's picture are only wanted while there is glass over it.
    fn mind_frames(&mut self) {
        let play = &self.play;
        let glass = play.shown || play.offered.is_some() || play.card.is_some() || play.asking.is_some() || play.fast || self.menu.is_some() || self.out || !self.note.is_empty();
        let rests = play.rests() && !self.out && self.menu.is_none();
        let up = match (rests, play.shown, play.panel.is_some()) {
            (true, ..) => 1080,
            (_, true, true) => MAKE_ROOM + ROOM_FOR_PANEL,
            (_, true, false) => MAKE_ROOM,
            _ => 0,
        };
        let wanted = (glass && self.set.glass, up);
        if wanted != play.frames {
            self.play.frames = wanted;
            player::tell(Order::Frames { on: wanted.0, up: up as f32 / 1080. });
        }
    }

    pub fn play_rest(&self) -> Option<Duration> {
        let play = &self.play;
        let mut soon: Vec<Duration> = Vec::new();
        if play.shown {
            // (The line moves a point about twice a second.)
            soon.push(Duration::from_millis(250));
        }
        if play.paused {
            if play.len > 0 && since(play.touched) < RESTS_AFTER {
                soon.push(RESTS_AFTER - since(play.touched) + Duration::from_millis(20));
            }
            // (Its clock.)
            soon.push(Duration::from_secs(20));
        } else {
            soon.extend(play.next_words());
        }
        if let Sleep::At(when, _) = play.sleep {
            soon.push(when.saturating_duration_since(now()));
        }
        soon.into_iter().min().map(|rest| rest.max(Duration::from_millis(8)))
    }

    fn show_buttons(&mut self, shown: bool) {
        self.play.shown = shown;
        if !shown {
            self.play.panel = None;
            self.play.at = At::Line;
        }
    }

    fn come_out(&mut self) {
        self.play.touched = now();
        if !self.play.shown && !self.play.live {
            let id = &self.film.id;
            self.play.others = core::read(|tv| {
                let all = tv.going_on.items.iter();
                all.filter(|item| item.library_item.id != *id && !is_live(&item.library_item.r#type)).take(12).map(|item| goes_on_with(tv, item)).collect()
            })
            .unwrap_or_default();
        }
        self.show_buttons(true);
    }

    // ------------------------------------------------------------ what the core and the player say

    pub fn fill_player(&mut self) {
        let Some((next, mut outer)) = core::read(|tv| {
            let mut found: Vec<(String, String, String)> = Vec::new();
            for page in &tv.player.subtitles {
                if let Some(Loadable::Ready(subtitles)) = &page.content {
                    let from = tv.ctx.profile.addons.iter().find(|addon| addon.transport_url == page.request.base).map(|addon| addon.manifest.name.clone()).unwrap_or_default();
                    found.extend(subtitles.iter().map(|one| (one.lang.clone(), from.clone(), one.url.to_string())));
                }
            }
            let next = tv.player.next_video.as_ref().map(|video| {
                let number = video.series_info.as_ref().map(|info| format!("S{}, E{}", info.season, info.episode)).unwrap_or_default();
                Next { title: video.title.clone(), line: number, picture: video.thumbnail.clone().unwrap_or_default() }
            });
            (next, found)
        }) else {
            return;
        };
        let own = self.playing.and_then(|place| self.sources.get(place)).map(|source| source.stream.subtitles.clone()).unwrap_or_default();
        outer.extend(own.into_iter().map(|one| (one.lang, "This Source".to_owned(), one.url.to_string())));
        // The languages of this home first, no more than three of each.
        let ours = [self.words_language(), self.set.subs2.clone(), "eng".to_owned(), "dan".to_owned()];
        let rank = |lang: &str| ours.iter().position(|one| !one.is_empty() && short(one) == short(lang)).unwrap_or(9);
        outer.sort_by_key(|(lang, ..)| (rank(lang), language(lang)));
        let mut many: HashMap<String, usize> = HashMap::new();
        outer.retain(|(lang, ..)| {
            let count = many.entry(short(lang).to_owned()).or_default();
            *count += 1;
            *count <= 3
        });
        self.play.outer = outer;
        // A playlist knows better what comes next.
        self.play.next = match self.play.queue.front() {
            Some(one) => Some(Next { title: one.name.clone(), line: one.line(), picture: one.shown().back }),
            None => {
                // (A picture of what nobody has seen yet can give something away.)
                let hides = core::read(|tv| tv.ctx.profile.settings.hide_spoilers).unwrap_or(false);
                next.map(|next| Next { picture: if next.picture.is_empty() || hides { self.film.back.clone() } else { next.picture }, ..next })
            }
        };
        self.words_by_themselves();
        self.refresh_menu();
    }

    /// The wanted language isn't in the film: an add-on's.
    fn words_by_themselves(&mut self) {
        let wanted = habits::of(&self.film.id).and_then(|habit| habit.subtitles).unwrap_or_else(|| self.words_language());
        let second = self.set.subs2.clone();
        let play = &self.play;
        if play.len == 0 {
            return;
        }
        let find = |lang: &str| play.outer.iter().find(|(other, ..)| !lang.is_empty() && short(other) == short(lang)).map(|(_, _, link)| link.clone());
        let first = find(&wanted).filter(|_| !play.chose_words && !play.text.iter().any(|track| short(&track.lang) == short(&wanted)));
        let second = find(&second).filter(|link| play.second_from.is_empty() && short(&second) != short(&wanted) && *link != play.cues_from);
        if let Some(link) = first {
            self.play.chose_words = true;
            self.load_words(link, false);
        }
        if let Some(link) = second {
            self.load_words(link, true);
        }
    }

    fn words_are_on(&self) -> bool {
        !self.play.cues_from.is_empty() || self.play.text.iter().any(|track| track.on)
    }

    /// Skipped back a little: something wasn't understood. Subtitles help until the film is where it was.
    fn say_again(&mut self, to: u64) {
        let Some(origin) = self.play.origin.filter(|origin| to + 3_000 < *origin && *origin <= to + 45_000) else { return };
        if let Some((from, until)) = &mut self.play.missed {
            (*from, *until) = ((*from).min(to), (*until).max(origin + 2_000));
            return;
        }
        if !self.set.again || self.words_are_on() {
            return;
        }
        // In the language that is chosen for subtitles, else in the one that is spoken.
        let spoken = self.play.audio.iter().find(|track| track.on).map(|track| track.lang.clone()).unwrap_or_default();
        let langs = [self.words_language(), self.set.subs2.clone(), spoken, "eng".to_owned()];
        let play = &self.play;
        let found = langs.iter().filter(|lang| !lang.is_empty()).find_map(|lang| {
            let own = play.text.iter().find(|track| short(&track.lang) == short(lang)).map(|track| (track.id.clone(), false));
            own.or_else(|| play.outer.iter().find(|(other, ..)| short(other) == short(lang)).map(|(_, _, link)| (link.clone(), true)))
        });
        match found {
            Some((link, true)) => self.load_words(link, false),
            Some((id, false)) => player::tell(Order::Text { id }),
            None => return,
        }
        self.play.missed = Some((to, origin + 2_000));
    }

    /// The film is where it was, or somewhere else altogether.
    fn said_again(&mut self) {
        let Some((from, until)) = self.play.missed else { return };
        let at = self.play.clock();
        if self.play.to.is_none() && (at >= until || at + 4_000 < from) {
            self.play.missed = None;
            self.play.cues.clear();
            self.play.cues_from.clear();
            player::tell(Order::Text { id: String::new() });
        }
    }

    fn load_words(&mut self, link: String, second: bool) {
        if second {
            self.play.second.clear();
            self.play.second_from.clone_from(&link);
        } else {
            self.play.cues.clear();
            self.play.cues_from.clone_from(&link);
            player::tell(Order::Text { id: String::new() });
        }
        let fit = self.set.fit;
        env::spawn(async move {
            let cues = async {
                let answer = env::client().get(&link).send().await.ok()?.error_for_status().ok()?;
                Some(subs::parse(&subs::decode(&answer.bytes().await.ok()?)))
            }
            .await
            .unwrap_or_default();
            let found = !cues.is_empty();
            let same = link.clone();
            later(move |tv| {
                let play = &mut tv.play;
                let (from, place) = if second { (&mut play.second_from, &mut play.second) } else { (&mut play.cues_from, &mut play.cues) };
                if *from != same {
                    return;
                }
                if cues.is_empty() {
                    from.clear();
                    if !second {
                        tv.say("Those subtitles couldn’t be loaded");
                    }
                    return;
                }
                *place = cues;
            });
            if !found || !fit {
                return;
            }
            // They are put right by the film's own, whatever language those are in.
            for _ in 0..14 {
                match subtitle_match::ready() {
                    Some(true) => break,
                    Some(false) => return,
                    None => tokio::time::sleep(Duration::from_secs(1)).await,
                }
            }
            let Some(fit) = subtitle_match::compare(&link).await else { return };
            later(move |tv| {
                let play = &mut tv.play;
                let (from, cues) = if second { (&play.second_from, &mut play.second) } else { (&play.cues_from, &mut play.cues) };
                if *from != link || (play.late != 0 && !second) {
                    return;
                }
                for cue in cues.iter_mut() {
                    let move_ = |at: u64| ((at as f64 * fit.speed) as i64 + fit.delay).max(0) as u64;
                    (cue.from, cue.to) = (move_(cue.from), move_(cue.to));
                }
                if !second && (fit.delay.abs() >= 150 || (fit.speed - 1.).abs() > 1e-4) {
                    tv.say("Subtitles synced");
                }
            });
        });
    }

    pub fn heard(&mut self, said: Said) {
        match said {
            Said::Key { name } => return self.media_key(&name),
            Said::Open { kind, id } => return self.asked_from_outside(kind, id),
            Said::Kept { why } => return self.say(&why),
            Said::Mic { there } => {
                self.mic = there;
                self.search.keys.mic = there;
                return;
            }
            Said::Spoken { words } => return self.spoken(&words),
            Said::Trailer { on } => return self.trailer_said(on),
            // (A trailer over the whole screen says its end itself.)
            Said::Pos { .. } if self.trailer.full => return,
            _ => {}
        }
        if self.page != Page::Playing {
            return;
        }
        match said {
            Said::State { playing, waiting } => {
                let play = &mut self.play;
                play.ms = play.clock();
                play.when = now();
                if play.waiting && !waiting {
                    tracing::info!(took_ms = since(play.began).as_millis(), "the film goes");
                }
                play.waiting = waiting;
                if !waiting && playing == play.paused && play.asking.is_none() {
                    play.paused = !playing;
                    core::player(ActionPlayer::PausedChanged { paused: play.paused });
                }
            }
            Said::Pos { ms, len, ready } => {
                let play = &mut self.play;
                let first = play.len == 0 && len > 0;
                play.ms = ms;
                play.len = len;
                play.when = now();
                play.ready = ready;
                if first {
                    self.words_by_themselves();
                    self.ask_segments();
                    if self.play.back && !self.play.live {
                        core::player(ActionPlayer::Seek { time: ms, duration: len, device: DEVICE.into() });
                    }
                }
                let play = &mut self.play;
                if len > 0 && !play.waiting && play.to.is_none() && since(play.told) > Duration::from_secs(1) {
                    play.told = now();
                    core::player(ActionPlayer::TimeChanged { time: ms, duration: len, device: DEVICE.into() });
                }
            }
            Said::Tracks { audio, text } => {
                self.play.audio = audio;
                self.play.text = text;
                self.words_by_themselves();
                self.refresh_menu();
            }
            Said::Sound { direct } => self.play.direct = direct,
            Said::Picture { w, h, hdr, soft, .. } => {
                if soft {
                    self.no_av1();
                    return;
                }
                let size = match (w, h) {
                    (3200.., _) | (_, 1800..) => "4K",
                    (1800.., _) | (_, 1000..) => "1080p",
                    (1200.., _) | (_, 700..) => "720p",
                    _ => "SD",
                };
                self.play.marks = [size.to_owned(), hdr].into_iter().filter(|word| !word.is_empty()).collect();
            }
            // It was to go on from beyond this source's end: another cut of the film. From the start, then.
            Said::Ended if self.film.at > 0 && self.playing.is_some() && (self.play.len == 0 || self.film.at + 1000 >= self.play.len) => {
                tracing::info!("this source is shorter than where it was left");
                self.film.at = 0;
                if let Some(place) = self.playing {
                    self.start(place);
                }
            }
            Said::Ended => {
                core::player(ActionPlayer::Ended);
                // (Not wanted by itself, or put away this time. A playlist was asked for as a whole.)
                let stays = self.play.queue.is_empty() && (!self.set.card || self.play.card_gone);
                if self.play.sleep == Sleep::End || stays || !self.goes_on() {
                    self.play.ms = 0;
                    self.play.paused = true;
                    self.stop();
                }
            }
            Said::Failed { why } if !self.play.wonders => {
                tracing::warn!(why, "a source didn't play");
                cancel("slow");
                self.film.at = if self.play.len > 0 { self.play.clock() } else { self.film.at };
                self.play.waiting = true;
                // (Without the internet the others wouldn't play either.)
                if !["NETWORK", "IO_UNSPECIFIED"].iter().any(|word| why.contains(word)) {
                    return self.another_source();
                }
                self.play.wonders = true;
                let place = self.playing;
                env::spawn(async move {
                    let there = online::there().await;
                    later(move |tv| {
                        if tv.page != Page::Playing || tv.playing != place || !std::mem::take(&mut tv.play.wonders) {
                        } else if there {
                            tv.another_source();
                        } else {
                            tv.wait_for_internet();
                        }
                    });
                });
            }
            Said::Seek { ms } => {
                self.go(ms);
                self.come_out();
            }
            Said::Away => {
                if !self.play.paused {
                    self.pause(true);
                }
            }
            _ => {}
        }
    }

    /// It didn't play: the next one that is as good.
    fn another_source(&mut self) {
        if self.tried.len() < 4 {
            self.say("That source didn’t play. Trying the next one…");
            self.auto = Some(now() - Duration::from_secs(6));
            self.try_to_play();
        } else {
            self.stop();
            self.open_sources();
            self.say("None of the sources played. Choose another one.");
        }
    }

    /// The internet is gone. The film waits for it, and goes on by itself from where it was.
    fn wait_for_internet(&mut self) {
        let Some(place) = self.playing else { return };
        self.play.cut_off = true;
        self.show_buttons(false);
        env::spawn(async move {
            online::back().await;
            later(move |tv| {
                if tv.page == Page::Playing && tv.playing == Some(place) && tv.play.cut_off {
                    tv.start(place);
                }
            });
        });
    }

    /// AV1, and no chip for it: another source if there is one, and from now on those come last.
    fn no_av1(&mut self) {
        if !self.set.av1_last {
            self.set.av1_last = true;
            self.set.keep();
        }
        let other = self.sources.iter().position(|source| source.good && !source.is_av1() && !self.tried.contains(&source.url));
        if let Some(place) = other {
            tracing::info!("this box is too slow for AV1: another source");
            self.film.at = if self.play.len > 0 { self.play.clock() } else { self.film.at };
            self.say("Switched to a source that plays smoothly here");
            self.start(place);
        }
    }

    /// Where the opening, a recap and the credits are.
    fn ask_segments(&mut self) {
        if self.play.live || !self.set.skips || std::mem::replace(&mut self.play.asked_segments, true) {
            return;
        }
        let video = self.film.video.clone();
        let mut parts = video.split(':');
        let Some(id) = parts.next().filter(|id| id.starts_with("tt")) else { return };
        let (season, episode) = (parts.next().and_then(|n| n.parse().ok()), parts.next().and_then(|n| n.parse().ok()));
        let same = video.clone();
        let _task = theintrodb::fetch_segments(&tokio::runtime::Handle::current(), String::new(), "imdb_id", id.to_owned(), season, episode, (self.play.len / 1000) as i64, move |found| {
            later(move |tv| {
                if tv.page != Page::Playing || tv.film.video != same {
                    return;
                }
                let of = |segment: theintrodb::TidbSegment| {
                    let what = match segment.segment_type.as_str() {
                        "intro" => Skips::Intro,
                        "recap" => Skips::Recap,
                        "credits" => Skips::Credits,
                        _ => Skips::Preview,
                    };
                    let (from, to) = ((segment.start_secs * 1000.) as u64, (segment.end_secs * 1000.) as u64);
                    (to > from + 4000).then_some(Segment { what, from, to })
                };
                tv.add_segments(found.into_iter().filter_map(of).collect());
            });
        });
    }

    fn add_segments(&mut self, new: Vec<Segment>) {
        for segment in new {
            if !self.play.segments.iter().any(|other| other.what == segment.what && other.from < segment.to && segment.from < other.to) {
                self.play.segments.push(segment);
            }
        }
    }

    pub fn chapters_came(&mut self, found: Vec<Chapter>) {
        let ends = found.iter().skip(1).map(|chapter| chapter.at).chain(Some(u64::MAX));
        let segments = found
            .iter()
            .zip(ends)
            .filter_map(|(chapter, to)| {
                let what = match chapters::kind(&chapter.name)? {
                    "intro" => Skips::Intro,
                    "recap" => Skips::Recap,
                    "credits" => Skips::Credits,
                    _ => return None,
                };
                Some(Segment { what, from: chapter.at, to: to.min(if self.play.len > 0 { self.play.len } else { to }) })
            })
            .collect();
        self.play.chapters = found;
        self.add_segments(segments);
    }

    // ------------------------------------------------------------ what comes next

    /// By itself: into the next one, unless nobody has been there for long.
    fn goes_on(&mut self) -> bool {
        if self.play.next.is_none() {
            return false;
        }
        if habits::went_on() && self.set.awake {
            self.play.card = None;
            self.play.asking = Some(0);
            if !self.play.paused {
                self.pause(true);
            }
            return true;
        }
        self.next()
    }

    fn next(&mut self) -> bool {
        if let Some(one) = self.play.queue.pop_front() {
            self.play_one(&one);
            return true;
        }
        let Some(next) = core::read(|tv| tv.player.next_video.clone()).flatten() else { return false };
        if self.play.len > 0 && self.play.clock() > self.play.len * 8 / 10 {
            core::player(ActionPlayer::Ended);
        }
        player::tell(Order::Stop);
        let (queue, sleep) = (std::mem::take(&mut self.play.queue), self.play.sleep);
        self.play = Play { waiting: true, queue, sleep, ..Play::default() };
        self.film.video = next.id.clone();
        self.film.at = 0;
        self.film.chose = false;
        self.sources_for = next.id.clone();
        self.sources.clear();
        self.tried.clear();
        self.playing = None;
        core::load_film(&self.film.kind, &self.film.id, Some(&next.id));
        self.auto = Some(now());
        self.wait_to_play();
        self.play.line = next.series_info.as_ref().map(|info| format!("S{}, E{} · {}", info.season, info.episode, next.title)).unwrap_or_else(|| next.title.clone());
        true
    }

    /// Something of a playlist, and whatever is behind it.
    pub fn play_list(&mut self, mut items: VecDeque<One>) {
        let Some(first) = items.pop_front() else { return };
        self.play_one(&first);
        self.play.queue = items;
    }

    fn play_one(&mut self, one: &One) {
        let queue = std::mem::take(&mut self.play.queue);
        if self.page == Page::Playing {
            player::tell(Order::Stop);
            core::act(Some(Field::Player), Action::Unload);
        }
        self.page = Page::Title;
        self.open(&one.shown(), true);
        if let Some(video) = &one.video {
            self.film.video.clone_from(video);
            self.film.at = 0;
            self.sources_for.clone_from(video);
            core::load_film(&one.kind, &one.id, Some(video));
        }
        self.play.queue = queue;
    }

    // ------------------------------------------------------------ the line

    pub fn pause(&mut self, pause: bool) {
        let play = &mut self.play;
        play.ms = play.clock();
        play.when = now();
        play.paused = pause;
        if !pause {
            play.asking = None;
            play.origin = None;
        }
        player::tell(if pause { Order::Pause } else { Order::Play });
        core::player(ActionPlayer::PausedChanged { paused: pause });
    }

    /// The film goes there.
    fn go(&mut self, ms: u64) {
        let play = &mut self.play;
        let most = if play.len > 0 { play.len.saturating_sub(1500) } else { u64::MAX };
        play.ms = ms.min(most);
        play.when = now();
        play.to = None;
        play.since = None;
        if std::mem::take(&mut play.follows) {
            player::tell(Order::Scrub { on: false });
        }
        player::tell(Order::Seek { ms: play.ms });
        if play.len > 0 {
            core::player(ActionPlayer::Seek { time: play.ms, duration: play.len, device: DEVICE.into() });
        }
    }

    /// Left or right on the line: ten seconds, and faster and faster while it's held.
    fn slide(&mut self, key: &str, again: bool) {
        let play = &mut self.play;
        if play.live || play.len == 0 {
            return;
        }
        if !again {
            play.since = Some(now());
        }
        let held = play.since.map_or(0., |when| since(when).as_secs_f32());
        // (A remote says about twenty times a second that it's still held.)
        let by = if !again { 10_000 } else { (700. + (held * 1400.).min(7000.) * (play.len as f32 / 5_400_000.).clamp(0.35, 1.6)) as i64 };
        let here = play.clock();
        play.origin.get_or_insert(here);
        let to = play.to.unwrap_or(here).saturating_add_signed(if key == "left" { -by } else { by }).min(play.len.saturating_sub(1500));
        play.to = Some(to);
        // Without pictures of its own for the line the film goes along.
        if again && !play.peeks.there() {
            if !std::mem::replace(&mut play.follows, true) {
                player::tell(Order::Scrub { on: true });
            }
            player::tell(Order::Seek { ms: to });
        }
        after("settle", SETTLES, |tv: &mut Self| tv.settle());
    }

    pub fn line_let_go(&mut self) {
        if self.page == Page::Playing && self.play.to.is_some() {
            after("settle", Duration::from_millis(if self.play.paused { 700 } else { 380 }), |tv: &mut Self| tv.settle());
        }
    }

    fn settle(&mut self) {
        if self.page != Page::Playing {
            return;
        }
        if let Some(to) = self.play.to {
            self.say_again(to);
            self.go(to);
            if !self.play.paused {
                self.play.origin = None;
            }
        }
    }

    fn speed(&mut self, to: f32) {
        let play = &mut self.play;
        play.ms = play.clock();
        play.when = now();
        play.speed = to;
        player::tell(Order::Speed { to });
    }

    // ------------------------------------------------------------ the remote

    /// Held: faster, as long as it's held.
    pub fn play_held(&mut self) -> bool {
        let play = &self.play;
        if play.live || play.direct || play.paused || play.asking.is_some() || (play.shown && play.at != At::Line) || (!play.shown && (play.offered.is_some() || play.card.is_some())) {
            return false;
        }
        self.show_buttons(false);
        self.play.fast = true;
        self.speed(self.play.speed.max(1.) * 2.);
        true
    }

    pub fn play_let_go(&mut self) {
        if std::mem::take(&mut self.play.fast) {
            self.speed(self.play.speed / 2.);
        }
    }

    fn signs(&self) -> Vec<(Sign, &'static str)> {
        let mut signs = vec![(Sign::Words, "words"), (Sign::Sound, "sound"), (Sign::More, "gear")];
        if self.play.next.is_some() {
            signs.push((Sign::Next, "next"));
        }
        signs
    }

    /// What is under the line. (None of them opens the sources, which have a page of their own.)
    fn tabs_below(&self) -> Vec<(&'static str, Option<Panel>)> {
        if self.play.live {
            return vec![("Info", Some(Panel::Info)), ("Channels", Some(Panel::Channels)), ("Sources", None)];
        }
        let mut tabs = vec![("Info", Some(Panel::Info))];
        if !self.film.in_season.is_empty() {
            tabs.push(("Episodes", Some(Panel::Episodes)));
        }
        if self.play.chapters.len() > 1 {
            tabs.push(("Chapters", Some(Panel::Chapters)));
        }
        if !self.film.cast.is_empty() {
            tabs.push(("Cast", Some(Panel::Cast)));
        }
        if !self.play.others.is_empty() {
            tabs.push(("Continue Watching", Some(Panel::Going)));
        }
        tabs.push(("Sources", None));
        tabs
    }

    pub fn press_playing(&mut self, key: &str, again: bool) {
        if self.out {
            return self.press_sources(key);
        }
        if let Some(on) = self.play.asking {
            return self.press_asking(on, key);
        }
        // The film's page lies over it: any key brings the film back, and OK plays.
        if std::mem::take(&mut self.play.woke) {
            self.come_out();
            if key == "ok" {
                self.pause(false);
            }
            return;
        }
        if !self.play.shown {
            return self.press_hidden(key, again);
        }
        let signs = self.signs();
        let tabs = self.tabs_below();
        let play = &mut self.play;
        match (play.at, key) {
            (At::Panel(_), "back" | "up") => {
                play.at = At::Tab(tabs.iter().position(|(_, panel)| *panel == play.panel).unwrap_or(0));
                play.panel = None;
            }
            (_, "back") if play.panel.is_some() => play.panel = None,
            (_, "back") if play.to.is_some() || (play.paused && play.origin.is_some()) => {
                // Back to where it was.
                let origin = play.origin.take();
                cancel("settle");
                if let Some(origin) = origin {
                    self.go(origin);
                }
            }
            (_, "back") => self.show_buttons(false),
            (At::Line, "left" | "right") => self.slide(key, again),
            (At::Line, "ok") => {
                let moved = play.to.is_some();
                if moved {
                    cancel("settle");
                    self.settle();
                }
                self.play.origin = None;
                // (Moved while it played: it goes on from there.)
                if !(moved && !self.play.paused) {
                    self.pause(!self.play.paused);
                }
            }
            (At::Line, "up") => play.at = At::Sign(0),
            (At::Line, "down") => play.at = At::Tab(0),
            (At::Sign(place), "left") => play.at = At::Sign(place.saturating_sub(1)),
            (At::Sign(place), "right") => play.at = At::Sign((place + 1).min(signs.len() - 1)),
            (At::Sign(_), "down") => play.at = At::Line,
            (At::Sign(place), "ok") => self.press_sign(signs[place.min(signs.len() - 1)].0),
            (At::Tab(_), "up") => {
                play.panel = None;
                play.at = At::Line;
            }
            (At::Tab(place), "left" | "right") => {
                let to = if key == "left" { place.saturating_sub(1) } else { (place + 1).min(tabs.len() - 1) };
                play.at = At::Tab(to);
                if play.panel.is_some() {
                    play.panel = tabs[to].1;
                    if play.panel == Some(Panel::Cast) {
                        self.ask_faces();
                    }
                }
            }
            (At::Tab(place), "ok" | "down") => match tabs[place.min(tabs.len() - 1)].1 {
                None if key == "ok" => self.open_sources(),
                None => {}
                Some(panel) if play.panel == Some(panel) && panel == Panel::Info && key == "ok" => play.panel = None,
                Some(panel) => {
                    let into = play.panel == Some(panel) || panel != Panel::Info;
                    play.panel = Some(panel);
                    if into {
                        self.into_panel(panel);
                    }
                }
            },
            (At::Panel(col), "left") => play.at = At::Panel(col.saturating_sub(1)),
            (At::Panel(col), "right") => {
                let most = self.panel_many().saturating_sub(1);
                self.play.at = At::Panel((col + 1).min(most));
            }
            (At::Panel(col), "ok") => self.press_panel(col),
            _ => {}
        }
    }

    fn press_hidden(&mut self, key: &str, again: bool) {
        match key {
            "ok" if self.play.card.is_some() => {
                habits::awake();
                self.next();
            }
            "ok" if self.play.offered.is_some() => self.skip(),
            "ok" => {
                self.play.origin = None;
                self.pause(!self.play.paused);
                self.come_out();
            }
            "back" if self.play.card.is_some() => {
                self.play.card = None;
                self.play.card_gone = true;
            }
            // ("Skip Intro" goes by itself: nobody has to put it away before leaving.)
            "back" => self.stop(),
            "up" | "down" if self.play.live => self.zap(if key == "up" { 1 } else { -1 }),
            "left" | "right" if self.play.live => self.come_out(),
            "left" | "right" => {
                self.come_out();
                self.slide(key, again);
            }
            _ => {
                self.play.at = if key == "down" { At::Tab(0) } else { At::Line };
                self.come_out();
            }
        }
    }

    fn skip(&mut self) {
        let Some(segment) = self.play.segment().cloned() else { return };
        self.play.passed.insert((segment.what, segment.from));
        self.play.offered = None;
        self.go(segment.to);
    }

    fn press_asking(&mut self, on: usize, key: &str) {
        match (on, key) {
            (_, "left") => self.play.asking = Some(0),
            (_, "right") => self.play.asking = Some(1),
            (0, "ok") => {
                self.play.asking = None;
                self.next();
            }
            (_, "ok" | "back") => {
                self.play.asking = None;
                self.stop();
            }
            _ => {}
        }
    }

    fn press_sign(&mut self, sign: Sign) {
        let spot = draw::spot();
        match sign {
            Sign::Words => self.open_menu("Subtitles", spot, Grows::Over, |tv| tv.words_rows()),
            Sign::Sound => self.open_menu("Sound", spot, Grows::Over, |tv| tv.sound_rows()),
            Sign::More => self.open_menu("", spot, Grows::Over, |tv| tv.more_rows()),
            Sign::Next => {
                self.next();
            }
        }
    }

    /// The remote's own key for it.
    pub fn play_menu(&mut self) {
        if self.out || self.play.asking.is_some() || self.play.waiting {
            return;
        }
        if self.menu.is_some() {
            return self.close_menu();
        }
        self.come_out();
        self.play.panel = None;
        self.play.at = At::Sign(2);
        self.press_sign(Sign::More);
    }

    pub fn media_key(&mut self, name: &str) {
        self.play.touched = now();
        habits::awake();
        if self.trailer.full && matches!(name, "playpause" | "play" | "pause") {
            return self.press_trailer("ok");
        }
        if self.page != Page::Playing {
            match name {
                "search" if self.page == Page::Rows => {
                    self.go_to(Tab::Search);
                    self.side = None;
                }
                "play" | "playpause" => self.play_in_focus(),
                _ => {}
            }
            return;
        }
        match name {
            "playpause" => self.pause(!self.play.paused),
            "play" => self.pause(false),
            "pause" => self.pause(true),
            "forward" | "rewind" if self.play.live => {}
            "forward" => self.go(self.play.clock() + 30_000),
            "rewind" => {
                let here = self.play.clock();
                self.play.origin = Some(here);
                self.say_again(here.saturating_sub(30_000));
                self.go(here.saturating_sub(30_000));
                self.play.origin = None;
            }
            "stop" => return self.stop(),
            "next" => {
                self.next();
                return;
            }
            "previous" if !self.play.live => self.go(0),
            "channelup" if self.play.live => return self.zap(1),
            "channeldown" if self.play.live => return self.zap(-1),
            "captions" => {
                self.come_out();
                self.play.at = At::Sign(0);
                return self.press_sign(Sign::Words);
            }
            "info" => {
                self.come_out();
                self.play.at = At::Tab(0);
                self.play.panel = Some(Panel::Info);
                return;
            }
            _ => return,
        }
        self.come_out();
    }

    // ------------------------------------------------------------ the menus

    fn words_rows(&self) -> Vec<Entry> {
        let play = &self.play;
        let none = play.cues_from.is_empty() && !play.text.iter().any(|track| track.on);
        let mut rows = vec![Entry::new("Off", |tv, _| tv.choose_words(None, String::new())).is(Is::Chosen(none))];
        for track in &play.text {
            let name = if track.label.is_empty() { language(&track.lang) } else { track.label.clone() };
            let (id, lang) = (track.id.clone(), track.lang.clone());
            rows.push(Entry::new(name, move |tv, _| tv.choose_words(Some((id.clone(), false)), lang.clone())).is(Is::Chosen(track.on && play.cues_from.is_empty())));
        }
        for (lang, from, link) in &play.outer {
            let on = *link == play.cues_from;
            let (link, code) = (link.clone(), lang.clone());
            rows.push(Entry::new(language(lang), move |tv, _| tv.choose_words(Some((link.clone(), true)), code.clone())).value(from.clone()).is(Is::Chosen(on)));
        }
        if !none {
            let late = play.late as f32 / 1000.;
            rows.push(Entry::new("Timing", |tv, by| tv.move_words(if by < 0 { -100 } else { 100 })).value(if play.late == 0 { "0.0 s".to_owned() } else { format!("{late:+.1} s") }).sign("clock").is(Is::Turn).apart());
        }
        rows.push(Entry::new("Size", |tv, by| tv.size_words(if by < 0 { -1 } else { 1 })).value(format!("{:.0}%", self.set.size * 100.)).sign("size").is(Is::Turn));
        if none && let Some(size) = rows.last_mut() {
            size.apart = true;
        }
        if play.outer.len() > 1 {
            let on = play.outer.iter().find(|(_, _, link)| *link == play.second_from).map_or_else(|| "Off".to_owned(), |(lang, ..)| language(lang));
            rows.push(
                Entry::new("Second Language", |tv, _| {
                    let spot = draw::spot();
                    tv.open_menu("Second Language", spot, Grows::Over, |tv| tv.second_rows());
                })
                .value(on)
                .sign("words")
                .is(Is::Go),
            );
        }
        rows
    }

    fn second_rows(&self) -> Vec<Entry> {
        let play = &self.play;
        let off = Entry::new("Off", |tv, _| {
            tv.play.second.clear();
            tv.play.second_from.clear();
            tv.set.subs2.clear();
            tv.set.keep();
        });
        let mut rows = vec![off.is(Is::Chosen(play.second_from.is_empty()))];
        for (lang, from, link) in &play.outer {
            let on = *link == play.second_from;
            let (link, lang_) = (link.clone(), lang.clone());
            rows.push(
                Entry::new(language(lang), move |tv, _| {
                    tv.set.subs2.clone_from(&lang_);
                    tv.set.keep();
                    tv.load_words(link.clone(), true);
                })
                .value(from.clone())
                .is(Is::Chosen(on)),
            );
        }
        rows
    }

    /// `which`: a track of the film, or (true) an add-on's link. It's remembered for this show.
    fn choose_words(&mut self, which: Option<(String, bool)>, lang: String) {
        self.play.missed = None;
        self.play.chose_words = true;
        self.play.late = 0;
        player::tell(Order::Words { late: 0, size: self.set.size });
        habits::chose(&self.film.id, |habit| habit.subtitles = Some(lang));
        match which {
            Some((link, true)) => self.load_words(link, false),
            other => {
                self.play.cues.clear();
                self.play.cues_from.clear();
                player::tell(Order::Text { id: other.map(|(id, _)| id).unwrap_or_default() });
            }
        }
    }

    fn move_words(&mut self, by: i64) {
        self.play.late = (self.play.late + by).clamp(-60_000, 60_000);
        player::tell(Order::Words { late: self.play.late, size: self.set.size });
    }

    pub fn size_words(&mut self, by: i32) {
        self.set.size = ((self.set.size * 10.).round() + by as f32).clamp(6., 20.) / 10.;
        self.set.keep();
        player::tell(Order::Words { late: self.play.late, size: self.set.size });
    }

    fn sound_rows(&self) -> Vec<Entry> {
        let mut rows: Vec<Entry> = self
            .play
            .audio
            .iter()
            .map(|track| {
                let name = match (track.label.as_str(), language(&track.lang)) {
                    ("", language) => language,
                    (label, language) if label.contains(&language) => label.to_owned(),
                    (label, language) if language == "Unknown" => label.to_owned(),
                    (label, language) => format!("{language} · {label}"),
                };
                let (id, lang) = (track.id.clone(), track.lang.clone());
                Entry::new(name, move |tv, _| {
                    habits::chose(&tv.film.id, |habit| habit.audio = Some(lang.clone()));
                    player::tell(Order::Audio { id: id.clone() });
                })
                .is(Is::Chosen(track.on))
            })
            .collect();
        let many = rows.len();
        rows.extend(sound_switches(self));
        if many > 0 {
            rows[many].apart = true;
        }
        rows
    }

    fn more_rows(&self) -> Vec<Entry> {
        let mut rows = Vec::new();
        if !self.play.live {
            let speed = self.play.speed;
            let next = move |tv: &mut Tv, by: i32| {
                let at = SPEEDS.iter().position(|one| (one - tv.play.speed).abs() < 0.01).unwrap_or(1);
                let to = if by == 0 { (at + 1) % SPEEDS.len() } else { at.saturating_add_signed(by as isize).min(SPEEDS.len() - 1) };
                tv.speed(SPEEDS[to]);
            };
            rows.push(Entry::new("Speed", next).value(format!("{speed}×")).sign("speed").is(Is::Turn));
        }
        let sleep = match self.play.sleep {
            Sleep::Off => "Off".to_owned(),
            Sleep::End => if self.film.kind == "movie" { "End of Movie" } else { "End of Episode" }.to_owned(),
            Sleep::At(when, _) => format!("{} min", when.saturating_duration_since(now()).as_secs().div_ceil(60)),
        };
        rows.push(Entry::new("Sleep Timer", |tv, by| tv.turn_sleep(by)).value(sleep).sign("clock").is(Is::Turn));
        rows.extend(sound_switches(self));
        rows
    }

    fn turn_sleep(&mut self, by: i32) {
        const AFTER: [u32; 6] = [15, 30, 45, 60, 90, 120];
        let all: Vec<Sleep> = [Sleep::Off, Sleep::End].into_iter().chain(AFTER.map(|minutes| Sleep::At(now() + Duration::from_secs(u64::from(minutes) * 60), minutes))).collect();
        let at = all.iter().position(|one| match (one, self.play.sleep) {
            (Sleep::At(_, a), Sleep::At(_, b)) => *a == b,
            (a, b) => *a == b,
        });
        let to = at.unwrap_or(0) as i32 + if by < 0 { -1 } else { 1 };
        self.play.sleep = all[to.rem_euclid(all.len() as i32) as usize];
    }

    // ------------------------------------------------------------ under the line

    fn panel_many(&self) -> usize {
        match self.play.panel {
            Some(Panel::Info) => 2,
            Some(Panel::Episodes) => self.film.in_season.len(),
            Some(Panel::Chapters) => self.play.chapters.len(),
            Some(Panel::Cast) => self.film.cast.len(),
            Some(Panel::Going) => self.play.others.len(),
            Some(Panel::Channels) => self.live_around().0.len(),
            None => 0,
        }
    }

    fn into_panel(&mut self, panel: Panel) {
        let at = match panel {
            Panel::Info => 0,
            Panel::Episodes => self.film.in_season.iter().position(|place| self.film.parts[*place].id == self.film.video).unwrap_or(0),
            Panel::Chapters => self.play.chapters.iter().rposition(|chapter| chapter.at <= self.play.clock()).unwrap_or(0),
            Panel::Channels => self.live_around().1,
            Panel::Going => 0,
            Panel::Cast => {
                self.ask_faces();
                0
            }
        };
        if panel == Panel::Info && self.play.live {
            return;
        }
        self.play.at = At::Panel(at);
    }

    fn press_panel(&mut self, col: usize) {
        match self.play.panel {
            Some(Panel::Info) if col == 0 => {
                self.go(0);
                self.pause(false);
                self.show_buttons(false);
            }
            Some(Panel::Info) => self.stop(),
            Some(Panel::Episodes) => {
                let Some(id) = self.film.in_season.get(col).map(|place| self.film.parts[*place].id.clone()) else { return };
                if id != self.film.video {
                    self.stop();
                    self.play_part(&id);
                } else {
                    self.show_buttons(false);
                }
            }
            Some(Panel::Chapters) => {
                if let Some(at) = self.play.chapters.get(col).map(|chapter| chapter.at) {
                    self.go(at);
                    self.show_buttons(false);
                }
            }
            Some(Panel::Cast) => {
                if let Some(name) = self.film.cast.get(col).cloned() {
                    let picture = self.film.faces.get(&name).cloned().unwrap_or_default();
                    self.stop();
                    self.search_person(&name, &picture);
                }
            }
            Some(Panel::Going) => {
                if let Some(item) = self.play.others.get(col).cloned() {
                    self.stop();
                    self.open(&item, true);
                }
            }
            Some(Panel::Channels) => self.zap_to(col),
            None => {}
        }
    }
}

/// What makes talk easier to hear, here and in Settings.
pub fn sound_switches(tv: &Tv) -> [Entry; 2] {
    let tell = |tv: &mut Tv| {
        tv.set.keep();
        player::tell(Order::Sound { voices: tv.set.voices, night: tv.set.night });
    };
    [
        Entry::new("Enhance Dialogue", move |tv, _| {
            tv.set.voices = !tv.set.voices;
            tell(tv);
        })
        .sign("voice")
        .is(Is::Switch(tv.set.voices))
        .hint("Makes dialogue stand out over music and effects. The sound is decoded here instead of in your receiver."),
        Entry::new("Reduce Loud Sounds", move |tv, _| {
            tv.set.night = !tv.set.night;
            tell(tv);
        })
        .sign("moon")
        .is(Is::Switch(tv.set.night))
        .hint("Softens loud scenes and lifts quiet ones."),
    ]
}

/// A channel: it has no beginning and no end.
pub fn is_live(kind: &str) -> bool {
    let kind = kind.to_lowercase();
    kind == "tv" || ["live", "sport", "event", "iptv"].iter().any(|word| kind.contains(word))
}

// ------------------------------------------------------------------------------- how it looks

pub fn draw(tv: &mut Tv, g: &mut Gfx) {
    tv.tick();
    let resting = tv.play.rests() && !tv.out && tv.menu.is_none();
    // (It comes slowly, and is gone at once: whoever presses something wants the film.)
    let rests = g.glide("rests", 0, if resting { 1. } else { 0. }, if resting { 1.1 } else { 4. });
    let out = g.glide("playing", 0, if tv.play.shown && rests < 0.25 && !tv.play.fast { 1. } else { 0. }, 2.6);
    let panel = g.spring("panel", 0, if tv.play.panel.is_some() { 1. } else { 0. }, 2.2, 0.9);
    let moving = tv.play.to.is_some();
    if out > 0.01 {
        g.gradient(rect(0., 0., W, 260.), 0., black(0.45 * out), black(0.), (0., 1.));
        g.gradient(rect(0., 480., W, 600.), 0., black(0.), black(0.78 * out), (0., 1.));
        // (What lies under the line needs more of it.)
        g.gradient(rect(0., 300., W, 560.), 0., black(0.), black(0.55 * out * panel.clamp(0., 1.)), (0., 1.));
        g.rect(rect(0., 860., W, H - 860.), 0., black(0.55 * out * panel.clamp(0., 1.)));
    }
    // (The film stands still behind it while one looks for a place.)
    let looks = g.glide("looks", 0, if moving && tv.play.peeks.there() { 1. } else { 0. }, 3.);
    if looks > 0.01 {
        g.rect(rect(0., 0., W, H), 0., black(0.30 * looks));
    }
    words(tv, g, out, panel, rests);
    if tv.play.waiting && tv.play.asking.is_none() {
        let there = g.glide("cut off", 0, if tv.play.cut_off { 1. } else { 0. }, 2.);
        if there > 0.01 && tv.play.len > 0 {
            g.rect(rect(0., 0., W, H), 0., black(0.55 * there));
        }
        if tv.play.len == 0 {
            begins(tv, g);
        } else {
            busy(g, W / 2., H / 2.);
        }
        if there > 0.01 {
            let y = if tv.play.len == 0 { 760. } else { H / 2. + 110. };
            g.text("You’re not connected to the internet.\nThis goes on by itself when you are.", W / 2., y, font(31., 600).center().within(1200., 2).color(white(0.86 * there)));
        }
    }
    if rests > 0.01 {
        rests_page(tv, g, rests);
    }
    if tv.play.fast {
        g.look();
        let to = rect(W / 2. - 84., 54., 168., 62.);
        g.glass(to, Glass::default());
        g.text(&format!("{}×", tv.play.speed), to.cx() - 16., to.cy(), font(29., 700).center());
        g.sign("skip", to.cx() + 40., to.cy(), 28., WHITE);
    }
    offers(tv, g, out);
    if tv.play.asking.is_some() || g.glide("asking", 0, 0., 3.) > 0.01 {
        asking(tv, g);
    }
    if out < 0.01 {
        return;
    }
    controls(tv, g, out, panel);
}

/// Before its first picture: what it will be.
fn begins(tv: &Tv, g: &mut Gfx) {
    let there = 1.;
    draw::backdrop(&tv.film.back, &tv.film.other, g, 0.55, 0., there);
    g.rect(rect(0., 0., W, H), 0., black(0.35));
    title_in_middle(g, &tv.film.name, &tv.film.logo, 470.);
    if !tv.play.line.is_empty() {
        g.text(&tv.play.line, W / 2., 540., font(30., 600).center().within(1300., 1).color(white(0.8)));
    }
    busy(g, W / 2., 660.);
}

fn title_in_middle(g: &mut Gfx, name: &str, logo: &str, y: f32) {
    if let Some((tex, there)) = pictures::get(g, logo, Size::Logo) {
        let k = (760. / tex.w as f32).min(220. / tex.h as f32);
        let (w, h) = (tex.w as f32 * k, tex.h as f32 * k);
        g.picture(&tex, rect(W / 2. - w / 2., y - h, w, h), Look { tint: white(there), ..Default::default() });
    } else if pictures::missing(logo, Size::Logo) {
        g.text(name, W / 2., y - 50., font(76., 800).center().within(1500., 1));
    }
}

fn words(tv: &Tv, g: &mut Gfx, out: f32, panel: f32, rests: f32) {
    let (words, second) = tv.play.words_now();
    if words.is_empty() && second.is_empty() || rests > 0.3 {
        return;
    }
    let size = 50. * tv.set.size;
    let up = MAKE_ROOM as f32 * out + ROOM_FOR_PANEL as f32 * panel.clamp(0., 1.);
    let mut y = 1000. - up;
    if !words.is_empty() {
        let face = font(size, 600).center().within(1560., 4);
        let lines = g.lines(&words, face) as f32;
        y -= size * 1.24 * lines;
        on_film(g, &words, W / 2., y + size * 0.62, face, 1.);
    }
    if !second.is_empty() {
        let size = size * 0.76;
        let face = font(size, 600).center().within(1560., 3);
        let lines = g.lines(&second, face) as f32;
        y -= size * 1.24 * lines + 6.;
        on_film(g, &second, W / 2., y + size * 0.62, face, 0.86);
    }
}

/// "Skip Intro", and the card of the one that comes next.
fn offers(tv: &Tv, g: &mut Gfx, out: f32) {
    let play = &tv.play;
    let there = play.offered.filter(|_| play.card.is_none() && play.asking.is_none() && !play.waiting && !play.rests());
    let k = g.spring("pill", 0, if there.is_some() && out < 0.3 { 1. } else { 0. }, 2.6, 0.82);
    if k > 0.02 {
        thread_local!(static WORDS: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") });
        if let Some(((what, _), _)) = there {
            WORDS.set(match what {
                Skips::Intro => "Skip Intro",
                Skips::Recap => "Skip Recap",
                Skips::Credits => "Skip Credits",
                Skips::Preview => "Skip Preview",
            });
        }
        let wide = button_wide_with(g, WORDS.get());
        g.look();
        pill(g, rect(W - SIDE - wide, 878. + 40. * (1. - k), wide, 82.), "skip", WORDS.get(), k.clamp(0., 1.));
    }
    let card = g.spring("card", 0, if play.card.is_some() && out < 0.3 { 1. } else { 0. }, 2.3, 0.84);
    let (Some(next), true) = (&play.next, card > 0.02) else { return };
    let alpha = card.clamp(0., 1.);
    // As wide as its words need.
    let name = font(29., 700);
    let words = g.wide(&next.title, name).max(g.wide(&next.line, font(24., 600))).clamp(210., 330.);
    let wide = 24. + 299. + 28. + words + 34.;
    // (It is what OK does now: so it stands out as anything that the remote is on.)
    let to = rect(W - SIDE - wide, 744. + 60. * (1. - card), wide, 216.).times(lerp(0.94, 1., card));
    g.shadow(to.moved(0., 18.), 40., 70., 0.40 * alpha);
    g.look();
    g.glass(to, Glass { menu: true, radius: 40., alpha, cover: white(0.10), ..Default::default() });
    let picture = rect(to.x + 24., to.y + 24., 299., 168.);
    match pictures::get(g, &next.picture, Size::Wide) {
        Some((tex, there)) => g.picture(&tex, picture, Look { radius: 22., tint: white(alpha * there), dim: 0.4, part: Gfx::cover(&tex, picture), ..Default::default() }),
        None => g.rect(picture, 22., white(0.12 * alpha)),
    }
    // How long until it begins.
    let gone = play.card.map_or(0., |since| {
        if play.credits().is_some() { (tvkit::since(since).as_secs_f32() / CARD).clamp(0., 1.) } else { 1. - (play.len.saturating_sub(play.clock()) as f32 / NEAR_END as f32).clamp(0., 1.) }
    });
    if !play.paused && play.card.is_some() {
        g.moving = true;
    }
    let (cx, cy) = (picture.cx(), picture.cy());
    g.rect(rect(cx - 36., cy - 36., 72., 72.), 36., white(0.95 * alpha));
    g.sign("play", cx + 3., cy, 36., fade(INK, alpha));
    draw::progress(g, rect(picture.x + 18., picture.y + picture.h - 22., picture.w - 36., 7.), gone, alpha, (0., 0.));
    let x = picture.x + picture.w + 28.;
    let what = if play.queue.is_empty() { "Next Episode" } else { "Up Next" };
    g.text(what, x, to.y + 52., font(24., 600).color(white(0.70 * alpha)));
    let name = name.within(words + 6., 2);
    g.text(&next.title, x, to.y + 92., name.color(white(alpha)));
    let lines = g.lines(&next.title, name) as f32;
    g.text(&next.line, x, to.y + 92. + 36. * lines + 4., font(24., 600).within(words + 6., 1).color(white(0.76 * alpha)));
}

fn button_wide_with(g: &mut Gfx, words: &str) -> f32 {
    g.wide(words, font(31., 700)) + 126.
}

/// A white button that is there for a moment, already chosen.
fn pill(g: &mut Gfx, to: Rect, sign: &'static str, words: &str, alpha: f32) {
    let press = g.glide("press", 0, 0., 5.);
    let now = to.times(1. - 0.05 * press);
    g.shadow(now.moved(0., 12.), f32::MAX, 46., 0.34 * alpha);
    g.glass(now, Glass { cover: white(0.93), alpha, ..Default::default() });
    let ink = fade(INK, alpha);
    g.sign(sign, now.x + 52., now.cy(), 36., ink);
    g.text(words, now.x + 82., now.cy(), font(31., 700).color(ink));
}

fn asking(tv: &Tv, g: &mut Gfx) {
    let k = g.glide("asking", 0, if tv.play.asking.is_some() { 1. } else { 0. }, 2.4);
    if k < 0.01 {
        return;
    }
    g.rect(rect(0., 0., W, H), 0., black(0.62 * k));
    g.look();
    let up = 30. * (1. - k);
    g.text("Are You Still Watching?", W / 2., 440. + up, font(66., 700).center().color(white(k)));
    g.text(&format!("{}  ·  {}", tv.film.name, tv.play.next.as_ref().map(|next| next.line.clone()).unwrap_or_default()), W / 2., 520. + up, font(30., 600).center().within(1300., 1).color(white(0.7 * k)));
    let Some(on) = tv.play.asking else { return };
    if k > 0.3 {
        button(g, 81, rect(W / 2. - 420., 610. + up, 420. - 14., 82.), on == 0, "play", "Continue Watching");
        button(g, 82, rect(W / 2. + 14., 610. + up, 240., 82.), on == 1, "", "Stop");
    }
}

/// Paused, and nobody is there: what this is, how long it still takes, and what time it is.
fn rests_page(tv: &Tv, g: &mut Gfx, there: f32) {
    let (film, play) = (&tv.film, &tv.play);
    g.gradient(rect(0., 0., W, H), 0., black(0.80 * there), black(0.42 * there), (1., 0.));
    let k = there;
    let y = |v: f32| v + 24. * (1. - k);
    let time = chrono::Local::now().format("%H:%M").to_string();
    g.text(&time, W - SIDE, y(124.), font(76., 600).right().color(white(k)));
    title(g, &film.name, &film.logo, SIDE, y(500.), k, (680., 210.));
    let part = film.part_now();
    let mut at = y(552.);
    if let Some(part) = part {
        g.text(&format!("Season {}, Episode {}", part.season, part.episode), SIDE, at, font(27., 600).color(white(0.7 * k)));
        g.text(&part.title, SIDE, at + 46., font(40., 700).within(1000., 1).color(white(k)));
        at += 104.;
    } else {
        g.text(&film.line, SIDE, at, font(27., 600).color(white(0.8 * k)));
        at += 50.;
    }
    let words = part.map(|part| part.words.as_str()).filter(|words| !words.is_empty()).unwrap_or(&film.words);
    let face = font(28., 500).within(960., 4).color(white(0.84 * k));
    g.text(words, SIDE, at, face);
    at += g.lines(words, face) as f32 * 35. + 24.;
    let ends = ends_at(play.len.saturating_sub(play.clock()), play.speed);
    g.sign("pause", SIDE + 14., at, 28., white(0.8 * k));
    g.text(&format!("{}  ·  Ends at {ends}", left(play.clock(), play.len)), SIDE + 44., at, font(27., 600).color(white(0.8 * k)));
    // Who is in it.
    let mut x = SIDE;
    for said in film.friends.iter().take(5) {
        face_and_stars(g, said, x, at + 74., k);
        x += 150.;
    }
}

fn face_and_stars(g: &mut Gfx, said: &crate::friends::Said, x: f32, y: f32, k: f32) {
    face(g, &said.picture, &said.name, rect(x, y - 26., 52., 52.), k);
    if said.stars > 0. {
        g.sign("star", x + 74., y, 24., [1., 0.80, 0.28, k]);
        g.text(&format!("{}", said.stars), x + 90., y, font(25., 700).color(white(k)));
    }
}

fn ends_at(left: u64, speed: f32) -> String {
    let ends = chrono::Local::now() + chrono::Duration::milliseconds((left as f32 / speed.max(0.25)) as i64);
    ends.format("%H:%M").to_string()
}

fn controls(tv: &mut Tv, g: &mut Gfx, out: f32, panel: f32) {
    let signs = tv.signs();
    let tabs = tv.tabs_below();
    let film = &tv.film;
    let play = &tv.play;
    let clear_panel = panel.clamp(0., 1.);
    let up = 16. - 34. * (1. - out) + 294. * panel;
    let y = |v: f32| v - up;
    // What time it is, and when it will be over.
    let time = chrono::Local::now().format("%H:%M").to_string();
    g.text(&time, W - SIDE, 78. - 20. * (1. - out), font(33., 700).right().color(white(out)));
    if play.len > 0 {
        g.text(&format!("Ends at {}", ends_at(play.len.saturating_sub(play.clock()), play.speed)), W - SIDE, 116. - 20. * (1. - out), font(23., 600).right().color(white(0.66 * out)));
    }
    // (While one looks for a place there is only the line, and the picture of that place.)
    let looks = g.glide("signs away", 0, if play.to.is_some() && play.peeks.there() { 1. } else { 0. }, 4.);
    let quiet = (1. - 0.4 * clear_panel) * (1. - looks);
    // What it is.
    let mut facts = if play.live { tv.live_title() } else { play.line.clone() };
    if !play.live && facts.is_empty() {
        facts.clone_from(&film.short);
    }
    let wide = if facts.is_empty() { 0. } else { g.text(&facts, SIDE, y(772.), font(27., 600).within(1080., 1).color(white(0.80 * out * quiet))) };
    let mut x = SIDE + wide + if wide > 0. { 18. } else { 0. };
    for mark in &play.marks {
        let face = font(21., 700).color(white(0.88 * out * quiet));
        let wide = g.wide(mark, face) + 22.;
        g.rect(rect(x, y(772.) - 17., wide, 34.), 9., white(0.18 * out * quiet));
        g.text(mark, x + 11., y(772.) + 0.5, face);
        x += wide + 9.;
    }
    g.text(&film.name, SIDE, y(824.), font(54., 700).within(1200., 1).color(white(out * quiet)));
    g.look();
    // The signs, over the end of the line.
    let signs_there = out * (1. - looks);
    for (i, (_, sign)) in signs.iter().enumerate() {
        let to = rect(W - SIDE - (signs.len() - i) as f32 * 92. + 16., y(786.), 76., 76.);
        let on = play.at == At::Sign(i) && tv.menu.is_none() && !tv.out;
        if play.at == At::Sign(i) {
            draw::set_spot(to);
        }
        let lit = g.spring("play sign", i, if on { 1. } else { 0. }, 3.2, 0.75);
        let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
        let now = to.times(1. + 0.09 * lit - 0.05 * press);
        if lit > 0.02 {
            g.shadow(now.moved(0., 10. * lit), 40., 36., 0.3 * lit * signs_there);
        }
        g.glass(now, Glass { cover: white(0.93 * lit.clamp(0., 1.)), alpha: signs_there, clear: 1., ..Default::default() });
        g.sign(sign, now.cx(), now.cy(), 38., fade(mix(WHITE, INK, lit.clamp(0., 1.)), signs_there));
    }
    line(tv, g, out, y(904.));
    // Under it: what else there is to see.
    let play = &tv.play;
    let mut x = SIDE;
    for (i, (name, what)) in tabs.iter().enumerate() {
        let wide = g.wide(name, font(29., 700)) + 60.;
        let chosen = play.panel.is_some() && *what == play.panel;
        let on = play.at == At::Tab(i) && !tv.out;
        let lit = g.spring("play tab", i, if on { 1. } else { 0. }, 3.2, 0.78);
        let to = rect(x, y(972.), wide, 64.).times(1. + 0.06 * lit);
        if lit > 0.02 {
            g.shadow(to.moved(0., 10. * lit), 32., 34., 0.28 * lit * out);
        }
        g.glass(to, Glass { cover: white(if chosen { 0.22 + 0.71 * lit.clamp(0., 1.) } else { 0.93 * lit.clamp(0., 1.) }), alpha: out, clear: 1., ..Default::default() });
        g.text(name, to.cx(), to.cy(), font(29., 700).center().color(fade(mix(WHITE, INK, lit.clamp(0., 1.)), out)));
        x += wide + 20.;
    }
    if panel > 0.01 {
        under(tv, g, 1090. - 346. * panel, panel.clamp(0., 1.));
    }
}

/// The line itself is glass, and fills with light. Its knob turns to clear glass while it is moved.
fn line(tv: &mut Tv, g: &mut Gfx, out: f32, y: f32) {
    let play = &mut tv.play;
    if play.live && play.len == 0 {
        live_line(tv, g, out, y);
        return;
    }
    let on = play.at == At::Line;
    let thick = g.glide("line", 0, if on { 1. } else { 0. }, 3.);
    let tall = lerp(10., 14., thick);
    let line = rect(SIDE, y - tall / 2., W - 2. * SIDE, tall);
    g.glass(line, Glass { alpha: out, scale: 1., clear: 1., ..Default::default() });
    g.rect(rect(line.x, line.y, line.w * share(play.ready, play.len), tall), tall / 2., white(0.18 * out));
    let at = play.to.unwrap_or_else(|| play.clock()).min(play.len.max(1));
    let moving = play.to.is_some();
    let done = g.glide("done", 0, share(at, play.len), if moving { 5. } else { 4. });
    // Where the film was before one went looking.
    if let Some(origin) = play.origin.filter(|_| moving || play.paused) {
        let x = line.x + line.w * share(origin, play.len);
        g.rect(rect(x - 2., y - 13., 4., 26.), 2., white(0.55 * out));
    }
    let full = rect(line.x, line.y, (line.w * done).max(tall), tall);
    g.rect(full, tall / 2., white(0.95 * out));
    // Its chapters: a narrow gap at each.
    for chapter in play.chapters.iter().skip(1) {
        let x = line.x + line.w * share(chapter.at, play.len);
        g.rect(rect(x - 1.5, line.y - 0.5, 3., tall + 1.), 0., black(0.62 * out));
    }
    // The knob, as large as in Apple's film of it: 5.1 × 3.3 of the line, larger while it's held.
    let held = g.glide("held", 0, if moving { 1. } else { 0. }, 4.);
    let grown = g.spring("grown", 0, if moving { 1. } else { 0. }, 3.9, 0.6);
    let speed = {
        thread_local!(static LAST: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) });
        let before = LAST.replace(done);
        ((done - before).abs() * line.w / g.dt.max(0.001) / 2600.).min(1.)
    };
    let stretch = g.spring("stretch", 0, speed, 3.2, 0.34);
    let (w, h) = (52. * lerp(1., 1.40, grown) * (1. + 0.14 * stretch), 34. * lerp(1., 1.49, grown) * (1. - 0.12 * stretch));
    let x = (line.x + line.w * done).clamp(line.x + w / 2. - 4., line.x + line.w - w / 2. + 4.);
    let shown = g.glide("knob", 0, if on { 1. } else { 0. }, 3.4);
    if shown > 0.01 {
        if held > 0.01 {
            g.look();
        }
        g.knob(rect(x - w / 2., y - h / 2., w, h).times(lerp(0.4, 1., shown)), held, white(1.), shown * out);
    }
    // The times.
    let face = font(26., 600).color(white(0.94 * out));
    let time = clock(at);
    let wide = g.wide(&time, face);
    let end = if play.len > 0 { format!("−{}", clock(play.len.saturating_sub(at))) } else { String::new() };
    let last = g.text(&end, line.x + line.w, y + 44., face.right().color(white(0.72 * out)));
    let still = g.glide("paused", 0, if play.paused && !moving { 1. } else { 0. }, 5.);
    let label = x.clamp(line.x + wide / 2. + 32. * still, line.x + line.w - last - wide / 2. - 24.);
    if still > 0.02 {
        g.sign("pause", label - wide / 2. - 20., y + 44., 24., white(still * out));
    }
    g.text(&time, label, y + 44., face.center());
    // The picture of that place.
    let tex = if moving && play.peeks.there() { play.peeks.along(g, at) } else { None };
    let look = g.spring("peek", 0, if tex.is_some() { 1. } else { 0. }, 3., 0.84);
    // (Without a picture, or before the first one, only what the part is called.)
    let named = g.glide("peek name", 0, if moving && tex.is_none() { 1. } else { 0. }, 4.);
    if !moving && look < 0.02 {
        play.peeks.rest();
    }
    if look > 0.02 && let Some(tex) = tex.or_else(|| play.peeks.along(g, at)) {
        let k = lerp(0.7, 1., look);
        let alpha = look.clamp(0., 1.) * out;
        let whole = rect(x - 192., y - 60. - 216., 384., 216.);
        let whole = whole.moved(whole.x.clamp(SIDE, W - SIDE - whole.w) - whole.x, 0.);
        let to = rect(whole.cx() - whole.w * k / 2., whole.y + whole.h * (1. - k), whole.w * k, whole.h * k);
        g.shadow(to.moved(0., 14.), 22., 60., 0.5 * alpha);
        g.picture(&tex, to, Look { radius: 22., tint: white(alpha), shine: 0.25, dim: 0.35, part: Gfx::cover(&tex, whole), ..Default::default() });
        if let Some(chapter) = play.chapters.iter().rev().find(|chapter| chapter.at <= at) {
            g.text(&chapter.name, to.x + 18., to.y + to.h - 24., font(22., 600).within(to.w - 36., 1).color(white(((look - 0.4) / 0.6).clamp(0., 1.) * out)));
        }
    }
    // (Its name is never there twice: gone here before it comes on the picture.)
    let named = named * (1. - 2.5 * look).clamp(0., 1.);
    if named > 0.02
        && let Some(chapter) = play.chapters.iter().rev().find(|chapter| chapter.at <= at)
    {
        g.text(&chapter.name, label, y - 48., font(24., 600).center().color(white(named * out)));
    }
}

/// A channel has no beginning and no end: how much of the programme is over.
fn live_line(tv: &Tv, g: &mut Gfx, out: f32, y: f32) {
    let line = rect(SIDE, y - 5., W - 2. * SIDE, 10.);
    g.glass(line, Glass { alpha: out, scale: 1., clear: 1., ..Default::default() });
    let face = font(26., 600).color(white(0.90 * out));
    let (done, from, to) = tv.live_now().unwrap_or((1., String::new(), String::new()));
    g.rect(rect(line.x, line.y, (line.w * done).max(10.), 10.), 5., white(0.95 * out));
    g.text(&from, line.x, y + 44., face);
    g.text(&to, line.x + line.w, y + 44., face.right().color(white(0.72 * out)));
    let x = if from.is_empty() { SIDE } else { W / 2. - 40. };
    g.rect(rect(x, y + 27., 80., 34.), 9., [0.90, 0.20, 0.20, out]);
    g.text("LIVE", x + 40., y + 44.5, font(21., 800).center().color(white(out)));
}

/// The film's parts, each with a picture out of it where the file gives one.
fn chapters_under(tv: &mut Tv, g: &mut Gfx, top: f32, there: f32, col: usize) {
    let from = tv.lean;
    let play = &mut tv.play;
    let pictures = play.peeks.there();
    let size @ (w, h, gap) = if pictures { (330., 186., 34.) } else { (300., 116., 28.) };
    let many = play.chapters.len();
    let now = play.chapters.iter().rposition(|chapter| chapter.at <= play.clock());
    let slide = draw::slide(g, 72, if col == usize::MAX { now.unwrap_or(0) } else { col }, many, size, if pictures { 1 } else { 2 });
    if !pictures {
        g.look();
    }
    for c in draw::over(many, col.min(many)) {
        let to = rect(SIDE + c as f32 * (w + gap) - slide, top + if pictures { 6. } else { 20. }, w, h);
        if to.x > W + 40. || to.x + w < -40. {
            continue;
        }
        let on = c == col;
        let chapter = &play.chapters[c];
        let time = if now == Some(c) { format!("{}  ·  Now Playing", clock(chapter.at)) } else { clock(chapter.at) };
        let lit = g.spring("chapter", c, if on { 1. } else { 0. }, if pictures { 2.6 } else { 3.2 }, if pictures { 0.72 } else { 0.78 });
        if !pictures {
            let at = to.times(1. + 0.05 * lit);
            if on {
                draw::set_spot(to);
            }
            g.glass(at, Glass { radius: 30., cover: white(0.93 * lit.clamp(0., 1.)), alpha: there, ..Default::default() });
            let ink = fade(mix(WHITE, INK, lit.clamp(0., 1.)), there);
            g.text(&chapter.name, at.x + 28., at.y + 42., font(26., 700).within(w - 56., 1).color(ink));
            g.text(&time, at.x + 28., at.y + 78., font(23., 600).color(fade(ink, 0.62)));
            continue;
        }
        let press = g.glide("press", 0, 0., 5.) * if on { 1. } else { 0. };
        let tilt = draw::lean(g, c ^ 0x3C00, on, from);
        let k = 1. + 0.08 * lit - 0.05 * press;
        let at = to.times(k);
        if on {
            draw::set_spot(at);
        }
        g.shadow(at.moved(0., 22. * lit), 24. * k, 64., 0.5 * lit.max(0.) * there);
        g.tilted_rect(at, 24. * k, [0.13, 0.13, 0.15, there], tilt);
        // (A little into it: at its very beginning a film is often black.)
        let len = play.chapters.get(c + 1).map_or(play.len, |next| next.at).saturating_sub(chapter.at);
        if let Some(tex) = play.peeks.at(g, chapter.at + (len / 8).clamp(1500, 10_000).min(len / 2)) {
            g.picture(&tex, at, Look { radius: 24. * k, tint: white(there), tilt, shine: lit.max(0.), part: Gfx::cover(&tex, to), ..Default::default() });
        }
        let y = to.y + h + 36. + 10. * lit.clamp(0., 1.);
        g.text(&chapter.name, to.x + 2., y, font(25., 700).within(w, 1).color(white(there)));
        g.text(&time, to.x + 2., y + 32., font(22., 600).color(white(0.6 * there)));
    }
}

fn under(tv: &mut Tv, g: &mut Gfx, top: f32, there: f32) {
    thread_local!(static LAST: std::cell::Cell<Panel> = const { std::cell::Cell::new(Panel::Info) });
    if let Some(panel) = tv.play.panel {
        LAST.set(panel);
    }
    let col = if let At::Panel(col) = tv.play.at { col } else { usize::MAX };
    if LAST.get() == Panel::Chapters {
        return chapters_under(tv, g, top, there, col);
    }
    let tv = &*tv;
    let (film, play) = (&tv.film, &tv.play);
    let on = |col: usize| play.at == At::Panel(col);
    match LAST.get() {
        Panel::Info => {
            let to = rect(SIDE, top, W - 2. * SIDE, 286.);
            g.look();
            g.glass(to, Glass { menu: true, radius: 40., alpha: there, ..Default::default() });
            let picture = rect(to.x + 30., to.y + 30., 151., 226.);
            if let Some((tex, come)) = pictures::get(g, &film.poster, Size::Poster) {
                g.picture(&tex, picture, Look { radius: 16., tint: white(come * there), part: Gfx::cover(&tex, picture), ..Default::default() });
            }
            let x = picture.x + picture.w + 36.;
            let part = film.part_now();
            let name = part.map_or(film.name.as_str(), |part| part.title.as_str());
            g.text(name, x, to.y + 54., font(36., 700).within(1080., 1).color(white(there)));
            g.text(if film.short.is_empty() { &film.line } else { &film.short }, x, to.y + 98., font(25., 600).within(1080., 1).color(white(0.72 * there)));
            let words = part.map(|part| part.words.as_str()).filter(|words| !words.is_empty()).unwrap_or(&film.words);
            g.text(words, x, to.y + 142., font(26., 500).within(1080., 4).color(white(0.86 * there)));
            if !play.live && there > 0.5 {
                let x = to.x + to.w - 400.;
                button(g, 91, rect(x, to.y + 58., 364., 74.), on(0), "again", "From Beginning");
                button(g, 92, rect(x, to.y + 154., 364., 74.), on(1), "info", if part.is_some() { "Go to Show" } else { "Go to Movie" });
            }
        }
        Panel::Episodes => {
            let size @ (w, h, gap) = (330., 186., 34.);
            let slide = draw::slide(g, 71, if col == usize::MAX { 0 } else { col }, film.in_season.len(), size, 1);
            for c in draw::over(film.in_season.len(), col.min(film.in_season.len())) {
                let to = rect(SIDE + c as f32 * (w + gap) - slide, top + 6., w, h);
                if to.x > W + 40. || to.x + w < -40. {
                    continue;
                }
                let part = &film.parts[film.in_season[c]];
                let playing = part.id == film.video;
                crate::home::wide_card(g, hash(&part.id) ^ 71, to, on(c), tv.lean, &part.picture, &film.back, if playing { share(play.clock(), play.len) } else { part.progress }, part.veiled && !playing);
                let y = to.y + h + 36. + 10. * g.glide("part down", hash(&part.id) ^ 71, if on(c) { 1. } else { 0. }, 3.);
                g.text(&format!("{}. {}", part.episode, part.title), to.x + 2., y, font(25., 700).within(w, 1).color(white(there)));
                if playing {
                    g.text("Now Playing", to.x + 2., y + 32., font(22., 600).color(white(0.6 * there)));
                }
            }
        }
        Panel::Chapters => {}
        Panel::Cast => {
            let size @ (w, h, gap) = (170., 170., 52.);
            let many = film.cast.len();
            let slide = draw::slide(g, 72, if col == usize::MAX { 0 } else { col }, many, size, 3);
            for c in draw::over(many, col.min(many)) {
                let to = rect(SIDE + c as f32 * (w + gap) - slide, top + 8., w, h);
                if to.x < W + 40. && to.x + w > -40. {
                    let name = &film.cast[c];
                    crate::title::player_of(g, 9500 + c, to, on(c), name, film.faces.get(name).map_or("", String::as_str), there);
                }
            }
        }
        Panel::Going => {
            let size @ (w, h, gap) = (374., 210., 36.);
            let many = play.others.len();
            let slide = draw::slide(g, 73, if col == usize::MAX { 0 } else { col }, many, size, 1);
            for c in draw::over(many, col.min(many)) {
                let to = rect(SIDE + c as f32 * (w + gap) - slide, top + 14., w, h);
                if to.x < W + 40. && to.x + w > -40. {
                    let item = &play.others[c];
                    draw::going(g, hash(&item.id) ^ 73, to, on(c), tv.lean, item);
                }
            }
        }
        Panel::Channels => crate::live::around(tv, g, top, there, col),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(at: u64, segments: &[(Skips, u64, u64)]) -> Play {
        Play { ms: at, len: 2_400_000, paused: true, segments: segments.iter().map(|(what, from, to)| Segment { what: *what, from: *from, to: *to }).collect(), ..Play::default() }
    }

    #[test]
    fn what_can_be_skipped_now() {
        let all = [(Skips::Intro, 60_000, 150_000), (Skips::Credits, 2_300_000, 2_400_000)];
        assert_eq!(play(61_000, &all).segment().map(|one| one.what), Some(Skips::Intro));
        assert_eq!(play(149_000, &all).segment(), None);
        assert_eq!(play(200_000, &all).segment(), None);
        assert_eq!(play(0, &all).credits(), Some(2_300_000));
        // Credits in the first half are something else.
        assert_eq!(play(0, &[(Skips::Credits, 90_000, 150_000)]).credits(), None);
    }
}
