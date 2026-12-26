//! Posters and backgrounds: fetched once, kept on the disk, their corners already round.

use crate::env;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, OnceLock},
};
use tokio::sync::Semaphore;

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
            Self::Poster => (264, 396),
            Self::Wide => (448, 252),
            Self::Logo => (680, 220),
            Self::Full => (1280, 720),
        }
    }
    fn corner(self) -> f32 {
        match self {
            Self::Poster | Self::Wide => 24.,
            _ => 0.,
        }
    }
}

type Key = (String, Size);
const KEPT: usize = 170;

thread_local! {
    static HERE: RefCell<HashMap<Key, (Image, u64)>> = RefCell::default();
    static ASKED: RefCell<HashSet<Key>> = RefCell::default();
    static MISSING: RefCell<HashSet<String>> = RefCell::default();
    static NOW: RefCell<u64> = const { RefCell::new(0) };
}

/// The picture if it is here. If not it is fetched, and `came` is called on the screen's thread.
pub fn get(link: &str, size: Size, came: fn(&str)) -> Option<Image> {
    if link.is_empty() {
        return None;
    }
    let key = (link.to_owned(), size);
    let now = NOW.with_borrow_mut(|now| {
        *now += 1;
        *now
    });
    let here = HERE.with_borrow_mut(|here| {
        here.get_mut(&key).map(|(picture, used)| {
            *used = now;
            picture.clone()
        })
    });
    if here.is_some() || !ASKED.with_borrow_mut(|asked| asked.insert(key.clone())) {
        return here;
    }
    env::spawn(async move {
        static ROOM: OnceLock<Arc<Semaphore>> = OnceLock::new();
        let room = ROOM.get_or_init(|| Arc::new(Semaphore::new(6))).clone();
        let _place = room.acquire_owned().await;
        let picture = fetch(&key.0, size).await;
        let _ = slint::invoke_from_event_loop(move || {
            let Some(picture) = picture else {
                // (Not asked again this time.)
                MISSING.with_borrow_mut(|missing| missing.insert(key.0.clone()));
                return came(&key.0);
            };
            ASKED.with_borrow_mut(|asked| asked.remove(&key));
            HERE.with_borrow_mut(|here| {
                if here.len() >= KEPT {
                    let mut ages: Vec<u64> = here.values().map(|(_, used)| *used).collect();
                    ages.sort_unstable();
                    let old = ages[KEPT / 4];
                    here.retain(|_, (_, used)| *used > old);
                }
                here.insert(key.clone(), (Image::from_rgba8_kept(picture), now));
            });
            came(&key.0);
        });
    });
    None
}

/// It was asked for, and there is none.
pub fn missing(link: &str) -> bool {
    MISSING.with_borrow(|missing| missing.contains(link))
}

async fn fetch(link: &str, size: Size) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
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

fn prepare(bytes: &[u8], size: Size) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    use image::imageops::FilterType::Triangle;
    let picture = image::load_from_memory(bytes).ok()?;
    let (w, h) = size.fits();
    let mut picture = match size {
        Size::Logo => picture.resize(w, h, Triangle),
        _ => picture.resize_to_fill(w, h, Triangle),
    }
    .into_rgba8();
    round(&mut picture, size.corner());
    Some(SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height()))
}

/// Apple's corners, not quarter circles: they start sooner and turn softly.
fn round(picture: &mut image::RgbaImage, corner: f32) {
    if corner <= 0. {
        return;
    }
    let (w, h) = picture.dimensions();
    let reach = corner * 1.45;
    for y in 0..reach.ceil() as u32 {
        for x in 0..reach.ceil() as u32 {
            let (a, b) = (1. - (x as f32 + 0.5) / reach, 1. - (y as f32 + 0.5) / reach);
            let far = (a.max(0.).powf(3.6) + b.max(0.).powf(3.6)).powf(1. / 3.6);
            let there = ((1. - far) * reach + 0.5).clamp(0., 1.);
            for (x, y) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let alpha = &mut picture.get_pixel_mut(x, y).0[3];
                *alpha = (f32::from(*alpha) * there) as u8;
            }
        }
    }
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
