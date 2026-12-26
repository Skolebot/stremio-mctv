//! Posters and backgrounds: fetched once, kept on the disk, and on the graphics chip while they are shown.

use crate::{app::Tv, env};
use std::{
    cell::RefCell,
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    rc::Rc,
    sync::{Arc, OnceLock},
};
use tokio::sync::Semaphore;
use tvkit::{Gfx, Tex};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Size {
    Poster,
    Wide,
    Logo,
    Full,
}

impl Size {
    fn fits(self) -> (u32, u32) {
        match self {
            Self::Poster => (280, 420),
            Self::Wide => (480, 270),
            Self::Logo => (760, 260),
            Self::Full => (1280, 720),
        }
    }
}

enum Is {
    Asked,
    Came(u32, u32, Vec<u8>),
    Here(Rc<Tex>, u64),
    Missing,
}

/// So much of the graphics chip's memory: about 60 cards and a few backgrounds.
const MOST: u64 = 96 << 20;

thread_local! {
    static ALL: RefCell<HashMap<(String, Size), Is>> = RefCell::default();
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
            Some(Is::Asked | Is::Missing) => return None,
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
        let Some(Is::Came(w, h, bytes)) = all.remove(&key) else { return None };
        let tex = Rc::new(g.upload(w, h, &bytes, true));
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
        g.put("picture", which, 0.);
        g.moving = true;
        all.insert(key, Is::Here(tex.clone(), now));
        Some((tex, 0.))
    })
}

/// It was asked for, and there is none.
pub fn missing(link: &str, size: Size) -> bool {
    link.is_empty() || ALL.with_borrow(|all| matches!(all.get(&(link.to_owned(), size)), Some(Is::Missing)))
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
        let came = fetch(&key.0, key.1).await;
        tvkit::later(move |_: &mut Tv| {
            ALL.with_borrow_mut(|all| all.insert(key, came.map_or(Is::Missing, |(w, h, bytes)| Is::Came(w, h, bytes))));
        });
    });
}

async fn fetch(link: &str, size: Size) -> Option<(u32, u32, Vec<u8>)> {
    let mut hash = DefaultHasher::new();
    link.hash(&mut hash);
    let file = env::home().join("pictures").join(format!("{:016x}", hash.finish()));
    let bytes = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(_) => {
            let answer = env::client().get(link).send().await.ok()?;
            if !answer.status().is_success() {
                return None;
            }
            let bytes = answer.bytes().await.ok()?.to_vec();
            let _ = env::write_whole(&file, &bytes);
            bytes
        }
    };
    let made = tokio::task::spawn_blocking(move || prepare(&bytes, size)).await.ok()?;
    if made.is_none() {
        let _ = tokio::fs::remove_file(&file).await;
    }
    made
}

fn prepare(bytes: &[u8], size: Size) -> Option<(u32, u32, Vec<u8>)> {
    use image::imageops::FilterType::Triangle;
    let picture = image::load_from_memory(bytes).ok()?;
    let (w, h) = size.fits();
    let mut picture = match size {
        Size::Logo => {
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
