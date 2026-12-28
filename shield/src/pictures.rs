//! Posters and backgrounds: fetched once, kept on the disk, and on the graphics chip while they are shown.

use crate::{app::Tv, env, profile_card};
use std::{
    cell::RefCell,
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tvkit::{Gfx, Tex};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Size {
    Poster,
    Wide,
    Logo,
    Full,
    /// A channel's own small sign, as large as it goes into this.
    Mark,
    /// Somebody's picture, as it is.
    Face,
    /// The same of somebody famous: larger, and of a tall picture the upper part, where the face is.
    Portrait,
    /// The same as a card (`profile_card.rs`), and its colours: [`tones`].
    Card,
}

impl Size {
    fn fits(self) -> (u32, u32) {
        match self {
            Self::Poster => (280, 420),
            Self::Wide => (480, 270),
            Self::Logo => (760, 260),
            // (The television makes 4K of what is drawn here: more would only cost.)
            Self::Full => (1920, 1080),
            Self::Mark => (300, 150),
            Self::Face => (160, 160),
            Self::Portrait => (220, 220),
            Self::Card => (profile_card::SIDE as u32, profile_card::SIDE as u32),
        }
    }
}

enum Is {
    Asked,
    /// And when, in pictures of the screen.
    Came(u32, u32, Vec<u8>, u64),
    /// A large one on its way to the graphics chip: how many rows are there, and when the last of them went.
    Coming(Rc<Tex>, Vec<u8>, u32, u64),
    Here(Rc<Tex>, u64),
    /// Until then it isn't asked for again.
    Missing(Instant),
}

/// So much of the graphics chip's memory: about 60 cards and a few backgrounds.
const MOST: u64 = 112 << 20;
/// So many rows of a large one with each picture of the screen.
const ROWS: u32 = 216;

thread_local! {
    static ALL: RefCell<HashMap<(String, Size), Is>> = RefCell::default();
    static TONES: RefCell<HashMap<String, [[f32; 3]; 4]>> = RefCell::default();
    static DARK: RefCell<HashMap<String, bool>> = RefCell::default();
    static CLOCK: RefCell<(u64, u64, u32)> = const { RefCell::new((0, 0, 0)) };
}

/// Once for every picture of the screen that is drawn.
pub fn tick() {
    CLOCK.with_borrow_mut(|clock| {
        clock.0 += 1;
        clock.2 = 0;
    });
}

fn size_of(tex: &Tex) -> u64 {
    u64::from(tex.w) * u64::from(tex.h) * 16 / 3
}

/// The picture if it is here, and how much of it there is yet (it fades in). If not it is fetched.
pub fn get(g: &mut Gfx, link: &str, size: Size) -> Option<(Rc<Tex>, f32)> {
    if link.is_empty() {
        return None;
    }
    ALL.with_borrow_mut(|all| {
        let key = (link.to_owned(), size);
        let which = tvkit::hash(link) ^ size as usize;
        let now = CLOCK.with_borrow(|clock| clock.0);
        match all.get_mut(&key) {
            Some(Is::Here(tex, used)) => {
                *used = now;
                return Some((tex.clone(), g.glide("picture", which, 1., 2.6)));
            }
            // (No answer isn't the same as none there: it is asked for again after a while.)
            Some(Is::Missing(until)) if *until <= tvkit::now() => {
                ask(key.clone());
                all.insert(key, Is::Asked);
                return None;
            }
            Some(Is::Asked | Is::Missing(_)) => return None,
            Some(Is::Coming(tex, bytes, done, since)) => {
                g.moving = true;
                if *since == now {
                    return None;
                }
                let (row, from) = (tex.w as usize * 4, *done);
                let to = (from + ROWS).min(tex.h);
                g.rows(tex, from, &bytes[from as usize * row..to as usize * row], to == tex.h);
                (*done, *since) = (to, now);
                if to < tex.h {
                    return None;
                }
                let tex = tex.clone();
                g.put("picture", which, 0.);
                all.insert(key, Is::Here(tex.clone(), now));
                return Some((tex, 0.));
            }
            Some(Is::Came(..)) => {}
            None => {
                ask(key.clone());
                all.insert(key, Is::Asked);
                return None;
            }
        }
        // A few at a time: each takes a moment to hand over.
        if CLOCK.with_borrow_mut(|clock| {
            clock.2 += 1;
            clock.2 > if size == Size::Full { 1 } else { 3 }
        }) {
            g.moving = true;
            return None;
        }
        let Some(Is::Came(w, h, bytes, _)) = all.remove(&key) else { return None };
        let large = size == Size::Full;
        let tex = Rc::new(if large { g.room_for(w, h) } else { g.upload(w, h, &bytes, true) });
        let sum = CLOCK.with_borrow_mut(|clock| {
            clock.1 += size_of(&tex);
            clock.1
        });
        if sum > MOST {
            let mut old: Vec<_> = all
                .iter()
                .filter_map(|(key, is)| match is {
                    Is::Here(tex, used) if used + 90 < now => Some((*used, size_of(tex), key.clone())),
                    _ => None,
                })
                .collect();
            old.sort_unstable_by_key(|one| one.0);
            let mut over = sum - MOST * 3 / 4;
            for (_, size, key) in old {
                all.remove(&key);
                CLOCK.with_borrow_mut(|clock| clock.1 -= size.min(clock.1));
                over = over.saturating_sub(size);
                if over == 0 {
                    break;
                }
            }
        }
        g.moving = true;
        if large {
            all.insert(key, Is::Coming(tex, bytes, 0, now));
            return None;
        }
        g.put("picture", which, 0.);
        all.insert(key, Is::Here(tex.clone(), now));
        Some((tex, 0.))
    })
}

/// The four colours of a card that has come.
pub fn tones(link: &str) -> Option<[[f32; 3]; 4]> {
    TONES.with_borrow(|tones| tones.get(link).copied())
}

/// Whether a channel's sign is dark: it needs a light card then.
pub fn dark(link: &str) -> bool {
    DARK.with_borrow(|dark| dark.get(link).copied().unwrap_or(false))
}

/// It was asked for, and there is none.
pub fn missing(link: &str, size: Size) -> bool {
    link.is_empty() || ALL.with_borrow(|all| matches!(all.get(&(link.to_owned(), size)), Some(Is::Missing(_))))
}

/// It was asked for and hasn't come yet.
pub fn on_its_way(link: &str, size: Size) -> bool {
    ALL.with_borrow(|all| matches!(all.get(&(link.to_owned(), size)), Some(Is::Asked)))
}

/// Fetches it for later without showing it.
pub fn soon(link: &str, size: Size) {
    if link.is_empty() {
        return;
    }
    ALL.with_borrow_mut(|all| {
        let key = (link.to_owned(), size);
        if !all.contains_key(&key) {
            ask(key.clone());
            all.insert(key, Is::Asked);
        }
    });
}

fn ask(key: (String, Size)) {
    env::spawn(async move {
        static ROOM: OnceLock<Arc<Semaphore>> = OnceLock::new();
        let room = ROOM.get_or_init(|| Arc::new(Semaphore::new(6))).clone();
        let _place = room.acquire_owned().await;
        let mut came = match sharper(&key.0, key.1) {
            Some(link) => fetch(&link, key.1).await,
            None => Err(NEVER),
        };
        if came.is_err() {
            came = fetch(&key.0, key.1).await;
        }
        // (A card has its colours behind it.)
        let tones = came.as_mut().ok().filter(|_| key.1 == Size::Card).map(|(w, h, bytes)| {
            let colours = bytes.split_off((*w * *h * 4) as usize);
            std::array::from_fn(|i| std::array::from_fn(|c| f32::from(colours[i * 3 + c]) / 255.))
        });
        // (How light a sign is, where there is something of it.)
        let dark = came.as_ref().ok().filter(|_| key.1 == Size::Mark).map(|(_, _, bytes)| {
            let (mut light, mut much) = (0u64, 0u64);
            for pixel in bytes.chunks_exact(4) {
                light += u64::from(pixel[0]) * 3 + u64::from(pixel[1]) * 6 + u64::from(pixel[2]);
                much += u64::from(pixel[3]) * 10;
            }
            much > 0 && light * 100 / much < 26
        });
        tvkit::later(move |_: &mut Tv| {
            if let Some(dark) = dark {
                DARK.with_borrow_mut(|all| all.insert(key.0.clone(), dark));
            }
            if let Some(tones) = tones {
                TONES.with_borrow_mut(|all| all.insert(key.0.clone(), tones));
            }
            let tick = CLOCK.with_borrow(|clock| clock.0);
            ALL.with_borrow_mut(|all| {
                // (Fetched beforehand and never shown: those aren't kept for ever.)
                if all.values().filter(|is| matches!(is, Is::Came(..))).count() > 48 {
                    all.retain(|_, is| !matches!(is, Is::Came(.., since) if *since + 900 < tick));
                }
                let is = match came {
                    Ok((w, h, bytes)) => Is::Came(w, h, bytes, tick),
                    Err(again) => Is::Missing(tvkit::now() + again),
                };
                all.insert(key, is);
            });
        });
    });
}

/// Stremio's own pictures are there in full size as well.
fn sharper(link: &str, size: Size) -> Option<String> {
    (size == Size::Full && link.starts_with("https://images.metahub.space/background/medium/")).then(|| link.replace("/medium/", "/large/"))
}

const LATER: Duration = Duration::from_secs(45);
const NEVER: Duration = Duration::from_secs(12 * 60 * 60);

/// The picture, or when it is worth asking again.
async fn fetch(link: &str, size: Size) -> Result<(u32, u32, Vec<u8>), Duration> {
    let mut hash = DefaultHasher::new();
    link.hash(&mut hash);
    let file = env::home().join("pictures").join(format!("{:016x}", hash.finish()));
    // A card takes a while to make, so it is kept as it is.
    let card = env::home().join("pictures").join(format!("{:016x}-card", hash.finish()));
    let side = profile_card::SIDE;
    if size == Size::Card
        && let Ok(bytes) = tokio::fs::read(&card).await
        && bytes.len() == side * side * 4 + 12
    {
        return Ok((side as u32, side as u32, bytes));
    }
    let bytes = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(_) => {
            let answer = env::client().get(env::way(link)).send().await.map_err(|error| if error.is_builder() { NEVER } else { LATER })?;
            if !answer.status().is_success() {
                return Err(if answer.status().is_server_error() { LATER } else { NEVER });
            }
            let bytes = answer.bytes().await.map_err(|_| LATER)?.to_vec();
            let _ = env::write_whole(&file, &bytes);
            bytes
        }
    };
    let made = tokio::task::spawn_blocking(move || prepare(&bytes, size)).await.ok().flatten();
    if size == Size::Card
        && let Some((_, _, bytes)) = &made
    {
        let _ = env::write_whole(&card, bytes);
    }
    if made.is_none() {
        let _ = tokio::fs::remove_file(&file).await;
    }
    made.ok_or(NEVER)
}

fn prepare(bytes: &[u8], size: Size) -> Option<(u32, u32, Vec<u8>)> {
    use image::imageops::FilterType::Triangle;
    let picture = image::load_from_memory(bytes).ok()?;
    let (w, h) = size.fits();
    if size == Size::Card {
        let picture = picture.into_rgba8();
        let made = profile_card::make(&picture, picture.width() as usize, picture.height() as usize);
        let mut bytes: Vec<u8> = made.card.chunks_exact(4).flat_map(|p| [0, 1, 2, 3].map(|i| if i == 3 { p[3] } else { (u16::from(p[i]) * u16::from(p[3]) / 255) as u8 })).collect();
        bytes.extend(made.tones.as_flattened());
        return Some((w, h, bytes));
    }
    let mut picture = match size {
        Size::Portrait => {
            let (wide, tall) = (picture.width(), picture.height());
            let side = wide.min(tall);
            picture.crop_imm((wide - side) / 2, (tall - side) / 7, side, side).resize_exact(w, h, Triangle)
        }
        Size::Logo | Size::Mark => {
            // The empty edges of a drawn title would push it out of line.
            let whole = picture.into_rgba8();
            let (mut l, mut t, mut r, mut b) = (whole.width(), whole.height(), 0, 0);
            for (x, y, pixel) in whole.enumerate_pixels() {
                if pixel.0[3] > 24 {
                    (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
                }
            }
            if l >= r || t >= b {
                return None;
            }
            image::DynamicImage::from(image::imageops::crop_imm(&whole, l, t, r - l, b - t).to_image()).resize(w, h, Triangle)
        }
        _ if (picture.width(), picture.height()) == (w, h) => picture,
        _ => picture.resize_to_fill(w, h, Triangle),
    }
    .into_rgba8();
    for pixel in picture.pixels_mut() {
        let a = u16::from(pixel.0[3]);
        if a < 255 {
            for part in &mut pixel.0[..3] {
                *part = (u16::from(*part) * a / 255) as u8;
            }
        }
    }
    Some((picture.width(), picture.height(), picture.into_raw()))
}

/// Not more on the disk than this; the oldest go first.
pub fn tidy() {
    const MOST: u64 = 250 << 20;
    let Ok(folder) = std::fs::read_dir(env::home().join("pictures")) else { return };
    let mut files: Vec<_> = folder
        .flatten()
        .filter_map(|file| {
            let about = file.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), file.path()))
        })
        .collect();
    files.sort_unstable_by_key(|file| std::cmp::Reverse(file.0));
    let mut sum = 0;
    for (_, size, path) in files {
        sum += size;
        if sum > MOST {
            let _ = std::fs::remove_file(path);
        }
    }
}
