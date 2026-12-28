//! Pictures out of the film for its timeline, one at a time: the list of whole pictures is read from the film's own file,
//! and each comes with one small read (`keyframes.rs` of the PC app). Android draws it (`Tv.java`).

use crate::{
    app::{Tv, later},
    env,
    keyframes::Keyframes,
    player::{self, Order},
    subtitle_match,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tvkit::{Gfx, Tex};

/// So many are kept: each is small.
const MOST: usize = 120;
const AT_ONCE: usize = 2;

type Came = (u32, u32, Vec<u8>);

struct List {
    frames: Keyframes,
    link: String,
    headers: HashMap<String, String>,
    guess: Mutex<u64>,
}

#[derive(Default)]
pub struct Peeks {
    list: Option<Arc<List>>,
    asked: HashSet<usize>,
    /// Those to fetch: the newest is wanted most.
    waiting: VecDeque<usize>,
    out: usize,
    came: HashMap<usize, Came>,
    here: HashMap<usize, Rc<Tex>>,
    /// Those on which nothing is to be seen.
    black: HashSet<usize>,
    /// The oldest go first.
    order: VecDeque<usize>,
    /// The one that was shown last, until the next is here.
    last: Option<Rc<Tex>>,
    /// So many didn't come, one after the other.
    missed: u32,
}

/// Counted up with every film: an answer about the one before is let go.
static TURN: AtomicU64 = AtomicU64::new(0);

/// A part of the file, or why not. Whoever gives all of it instead isn't read.
fn read(link: &str, headers: &HashMap<String, String>, from: u64, many: u64) -> Result<Vec<u8>, String> {
    let work = async {
        let mut ask = env::client().get(link).header("Range", format!("bytes={from}-{}", from + many.max(1) - 1)).timeout(Duration::from_secs(20));
        for (name, value) in headers {
            ask = ask.header(name, value);
        }
        let answer = ask.send().await.map_err(|error| error.without_url().to_string())?;
        if answer.status().as_u16() != 206 {
            return Err(format!("no part of it: {}", answer.status().as_u16()));
        }
        Ok(answer.bytes().await.map_err(|error| error.without_url().to_string())?.to_vec())
    };
    tokio::runtime::Handle::current().block_on(work)
}

/// Where the link leads in the end: an add-on isn't asked again for every picture.
pub async fn led_to(link: &str, headers: &HashMap<String, String>) -> Option<String> {
    let mut ask = env::client().get(link).header("Range", "bytes=0-0").timeout(Duration::from_secs(20));
    for (name, value) in headers {
        ask = ask.header(name, value);
    }
    let answer = ask.send().await.ok()?;
    (answer.status().as_u16() == 206).then(|| answer.url().to_string())
}

impl Tv {
    /// Another film plays.
    pub fn peeks_begin(&mut self, link: String, headers: HashMap<String, String>) {
        let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        self.play.peeks = Peeks::default();
        env::spawn(async move {
            let Some(link) = led_to(&link, &headers).await else { return };
            let (chapters, frames) = tokio::join!(crate::chapters::of(&link, &headers), {
                let (link, headers) = (link.clone(), headers.clone());
                // (The film itself comes first.)
                async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    tokio::task::spawn_blocking(move || Keyframes::open(&|from, many| read(&link, &headers, from, many)).map(|frames| List { frames, link, headers, guess: Mutex::new(300 << 10) })).await
                }
            });
            if TURN.load(Ordering::Relaxed) != turn {
                return;
            }
            let list = match frames {
                Ok(Ok(list)) => {
                    tracing::info!(pictures = list.frames.len(), "the film's whole pictures are known");
                    subtitle_match::film_has(list.frames.subtitles.clone());
                    Some(Arc::new(list))
                }
                Ok(Err(why)) => {
                    tracing::info!(why, "no pictures for the timeline");
                    subtitle_match::film_has(vec![]);
                    None
                }
                Err(_) => None,
            };
            later(move |tv| {
                if TURN.load(Ordering::Relaxed) == turn {
                    tv.play.peeks.list = list;
                    tv.chapters_came(chapters);
                }
            });
        });
    }

    pub fn peek_came(&mut self, id: u64, w: u32, h: u32, bytes: Vec<u8>) {
        if id >> 32 != TURN.load(Ordering::Relaxed) & 0xFFFF_FFFF {
            return;
        }
        let peeks = &mut self.play.peeks;
        peeks.out = peeks.out.saturating_sub(1);
        if w > 0 {
            peeks.missed = 0;
            peeks.came.insert((id & 0xFFFF_FFFF) as usize, (w, h, bytes));
        } else if h == 0 {
            // (Android couldn't draw it. When it only didn't come over the internet, the next one may.)
            peeks.missed += 1;
        }
        peeks.fetch();
    }
}

impl Peeks {
    /// (A box that can't draw a second film beside the first one has none: then the film itself goes along.)
    pub fn there(&self) -> bool {
        self.list.is_some() && !(self.missed >= 5 && self.here.is_empty())
    }

    /// Nobody looks for a place any more.
    pub fn rest(&mut self) {
        self.last = None;
    }

    /// The picture nearest to this place in the film, if one is here, and asks for the right one.
    pub fn at(&mut self, g: &Gfx, ms: u64) -> Option<Rc<Tex>> {
        let list = self.list.clone()?;
        let index = list.frames.at(ms as f64 / 1000.);
        self.want(index);
        for (index, (w, h, bytes)) in self.came.drain() {
            if is_black(&bytes) {
                self.black.insert(index);
            }
            self.here.insert(index, Rc::new(g.upload(w, h, &bytes, false)));
            self.order.push_back(index);
            if self.order.len() > MOST
                && let Some(old) = self.order.pop_front()
            {
                self.here.remove(&old);
                self.asked.remove(&old);
            }
        }
        // (Until it comes one from nearby is better than none.)
        (0..6).flat_map(|off| [index.checked_sub(off), Some(index + off)]).flatten().find_map(|near| self.here.get(&near).cloned())
    }

    /// What a part of the film looks like: a little into it, as it begins black as often as not, or else further in.
    pub fn of_part(&mut self, g: &Gfx, from: u64, to: u64) -> Option<Rc<Tex>> {
        let long = to.saturating_sub(from);
        let mut found = None;
        for ms in [from + (long / 2).min(4000), from + long / 3, from + long * 2 / 3] {
            found = self.at(g, ms).or(found);
            let index = self.list.as_ref()?.frames.at(ms as f64 / 1000.);
            if !self.black.contains(&index) {
                break;
            }
        }
        found
    }

    /// The same for somebody who looks for a place: the one before stays until there is another.
    pub fn along(&mut self, g: &Gfx, ms: u64) -> Option<Rc<Tex>> {
        if let Some(found) = self.at(g, ms) {
            self.last = Some(found);
        }
        self.last.clone()
    }

    fn want(&mut self, index: usize) {
        if self.asked.insert(index) {
            self.waiting.push_back(index);
            // (Somebody went on quickly: what was only passed by isn't needed.)
            while self.waiting.len() > 3 {
                if let Some(old) = self.waiting.pop_front() {
                    self.asked.remove(&old);
                }
            }
            self.fetch();
        }
    }

    fn fetch(&mut self) {
        while self.out < AT_ONCE
            && let Some(index) = self.waiting.pop_back()
            && let Some(list) = self.list.clone()
        {
            self.out += 1;
            let id = (TURN.load(Ordering::Relaxed) << 32) | index as u64;
            tokio::task::spawn_blocking(move || {
                let mut guess = *list.guess.lock().unwrap_or_else(PoisonError::into_inner);
                let made = list.frames.picture(&|from, many| read(&list.link, &list.headers, from, many), index, &mut guess);
                *list.guess.lock().unwrap_or_else(PoisonError::into_inner) = guess;
                let folder = env::home().join("peeks");
                let file = folder.join(format!("{id:x}.mkv"));
                let kept = made.and_then(|bytes| std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, bytes)).map_err(|error| error.to_string()));
                match kept {
                    Ok(()) => player::tell(Order::Peek { file: file.to_string_lossy().into_owned(), id }),
                    Err(why) => {
                        tracing::debug!(why, "a picture didn't come");
                        crate::app::peeked(id, 0, 1, vec![]);
                    }
                }
            });
        }
    }
}

/// Nothing to be seen but perhaps a few letters.
fn is_black(rgba: &[u8]) -> bool {
    let (mut sum, mut many) = (0u64, 0u64);
    for pixel in rgba.chunks_exact(4).step_by(7) {
        sum += u64::from(pixel[0].max(pixel[1]).max(pixel[2]));
        many += 1;
    }
    sum < many * 14
}

/// What was left when the app was ended in the middle of it.
pub fn tidy() {
    let _ = std::fs::remove_dir_all(env::home().join("peeks"));
}
