//! Runs an app without a screen, told what to do in lines: `down right`, `wait 1.5`, `shot name`, `hold ok 0.8`, `type words`,
//! `film name.mp4` until `cut`: every picture on time, sixty a second, however long each takes here (with ffmpeg).

use crate::{App, Gfx, Press, idle, run, work};
use khronos_egl as egl;
use std::{
    io::{BufRead, Write},
    path::Path,
    time::{Duration, Instant},
};

/// Where the pretended film is, in milliseconds: its scenes last ten seconds each.
pub static FILM_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub const SCENE: u64 = 10_000;

/// The pictures that stand for the film (`TV_FILM`: one, or several with commas between), one scene each.
pub fn scenes() -> Vec<String> {
    std::env::var("TV_FILM").unwrap_or_default().split(',').filter(|one| !one.is_empty()).map(str::to_owned).collect()
}

/// Instead of scenes a real film (`TV_REEL`: a folder with one for each film, in it its pictures, 24 for each second): the one that runs.
pub static REEL: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// The file with the picture of that time, or the nearest before it that is there.
pub fn on_reel(small: bool) -> Option<(u64, std::path::PathBuf)> {
    let reel = REEL.lock().ok()?.clone()?;
    let number = FILM_AT.load(std::sync::atomic::Ordering::Relaxed) * 24 / 1000;
    let file = |number: u64| reel.join(format!("{}{number:05}.jpg", if small { "s" } else { "" }));
    (0..48).map(|back| number.saturating_sub(back)).find(|number| file(*number).exists()).map(|number| (number, file(number)))
}

/// The film, where nothing is drawn over it. With several scenes each moves slowly to one side.
fn over_the_film(g: &Gfx, bytes: &mut [u8], size: (u32, u32)) {
    const WIDER: u32 = 120;
    thread_local!(static LAST: std::cell::RefCell<(std::path::PathBuf, Vec<u8>)> = std::cell::RefCell::default());
    if g.has_film && let Some((_, file)) = on_reel(false) {
        LAST.with_borrow_mut(|(name, film)| {
            if *name != file && let Ok(picture) = image::open(&file) {
                let fits = picture.width() == size.0 && picture.height() == size.1;
                let picture = if fits { picture } else { picture.resize_exact(size.0, size.1, image::imageops::FilterType::Triangle) };
                *film = picture.into_rgba8().into_raw();
                *name = file;
            }
            for (over, under) in bytes.chunks_exact_mut(4).zip(film.chunks_exact(4)) {
                let through = 255 - u32::from(over[3]);
                if through > 0 {
                    for i in 0..3 {
                        over[i] = (u32::from(over[i]) + u32::from(under[i]) * through / 255).min(255) as u8;
                    }
                    over[3] = 255;
                }
            }
        });
        return;
    }
    static FILMS: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    let films = FILMS.get_or_init(|| {
        let all = scenes();
        let more = if all.len() > 1 { WIDER } else { 0 };
        let fill = |file: &String| Some(image::open(file).ok()?.resize_to_fill(size.0 + more, size.1, image::imageops::FilterType::Triangle).into_rgba8().into_raw());
        all.iter().filter_map(fill).collect()
    });
    if !g.has_film || films.is_empty() {
        return;
    }
    let at = FILM_AT.load(std::sync::atomic::Ordering::Relaxed);
    let film = &films[(at / SCENE) as usize % films.len()];
    let more = if films.len() > 1 { WIDER } else { 0 };
    let along = (at % SCENE) as f32 / SCENE as f32 * more.saturating_sub(1) as f32;
    let (whole, part) = (along as usize, (along.fract() * 256.) as u32);
    for (over, under) in bytes.chunks_exact_mut(size.0 as usize * 4).zip(film.chunks_exact((size.0 + more) as usize * 4)) {
        for (x, over) in over.chunks_exact_mut(4).enumerate() {
            let through = 255 - u32::from(over[3]);
            if through > 0 {
                let (a, b) = ((x + whole) * 4, (x + whole + usize::from(more > 0)) * 4);
                for i in 0..3 {
                    let under = (u32::from(under[a + i]) * (256 - part) + u32::from(under[b + i]) * part) >> 8;
                    over[i] = (u32::from(over[i]) + under * through / 255).min(255) as u8;
                }
                over[3] = 255;
            }
        }
    }
}

pub fn run(make: impl FnOnce(&mut Gfx) -> Box<dyn App>, pictures: &Path) {
    let lib = unsafe { libloading::Library::new("libEGL.so.1") }.expect("EGL");
    let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from(lib) }.expect("EGL 1.5");
    // Mesa's own, without a screen.
    let display = unsafe { egl.get_platform_display(0x31DD, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE]) }.expect("a display");
    egl.initialize(display).expect("EGL starts");
    egl.bind_api(egl::OPENGL_ES_API).expect("OpenGL ES");
    let config = egl
        .choose_first_config(display, &[egl::SURFACE_TYPE, egl::PBUFFER_BIT, egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::RED_SIZE, 8, egl::ALPHA_SIZE, 8, egl::NONE])
        .expect("a config")
        .expect("a config that fits");
    let context = egl.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE]).expect("a context");
    let surface = egl.create_pbuffer_surface(display, config, &[egl::WIDTH, 16, egl::HEIGHT, 16, egl::NONE]).expect("a surface");
    egl.make_current(display, Some(surface), Some(surface), Some(context)).expect("it is current");
    let gl = unsafe { glow::Context::from_loader_function(|name| egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const _)) };
    let mut g = Gfx::new(gl);
    let mut app = make(&mut g);
    let size = std::env::var("SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or((1920, 1080));
    let mut last = Instant::now();
    let mut dirty = true;
    let (mut frames, mut spent) = (0, Duration::ZERO);
    let camera: std::cell::RefCell<Option<std::process::Child>> = std::cell::RefCell::new(None);
    let mut wait = |app: &mut Box<dyn App>, g: &mut Gfx, seconds: f32| {
        if let Some(camera) = camera.borrow_mut().as_mut() {
            for _ in 0..(seconds * 60.).round() as u32 {
                run::film(Duration::from_nanos(16_666_667));
                work(&mut **app);
                g.begin(size, 1. / 60.);
                app.frame(g);
                g.end();
                let (_, _, mut bytes) = g.shot();
                over_the_film(g, &mut bytes, size);
                camera.stdin.as_mut().expect("a way in").write_all(&bytes).expect("ffmpeg takes it");
            }
            last = Instant::now();
            return (frames, spent);
        }
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        loop {
            dirty |= work(&mut **app);
            if dirty || g.moving {
                let now = Instant::now();
                g.begin(size, (now - last).as_secs_f32().min(0.1));
                last = now;
                app.frame(g);
                g.end();
                frames += 1;
                spent += now.elapsed();
                dirty = false;
            } else {
                last = Instant::now();
                std::thread::sleep(idle(app.rest()).unwrap_or(Duration::from_millis(20)).min(Duration::from_millis(20)));
                dirty = app.rest().is_some();
            }
            if Instant::now() > end {
                dirty = true;
                return (frames, spent);
            }
        }
    };
    wait(&mut app, &mut g, 0.3);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("wait") => {
                wait(&mut app, &mut g, words.next().and_then(|s| s.parse().ok()).unwrap_or(1.));
            }
            // The home screen, and back.
            Some("away") => app.shown(false),
            Some("here") => app.shown(true),
            Some("film") => {
                let name = pictures.join(words.next().unwrap_or("film.mp4"));
                let of = format!("{}x{}", size.0, size.1);
                run::film(Duration::ZERO);
                *camera.borrow_mut() = Some(std::process::Command::new("ffmpeg")
                    .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &of, "-r", "60", "-i", "-", "-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "15", "-pix_fmt", "yuv420p"])
                    .arg(name).stdin(std::process::Stdio::piped()).spawn().expect("ffmpeg"));
            }
            Some("cut") => {
                if let Some(mut film) = camera.borrow_mut().take() {
                    drop(film.stdin.take());
                    let _ = film.wait();
                }
            }
            Some("shot") => {
                let name = words.next().unwrap_or("shot");
                wait(&mut app, &mut g, 0.01);
                let (w, h, mut bytes) = g.shot();
                over_the_film(&g, &mut bytes, size);
                let picture = image::RgbaImage::from_raw(w, h, bytes).expect("as large as said");
                image::DynamicImage::from(picture).into_rgb8().save(pictures.join(format!("{name}.png"))).expect("saved");
            }
            Some("hold") => {
                let key = words.next().unwrap_or("ok");
                app.key(key, Press::Down);
                // (As a remote does it: a while nothing, and then twenty times a second.)
                let mut left: f32 = words.next().and_then(|s| s.parse().ok()).unwrap_or(0.8);
                wait(&mut app, &mut g, left.min(0.45));
                left -= 0.45;
                while left > 0. {
                    app.key(key, Press::Again);
                    wait(&mut app, &mut g, left.min(0.05));
                    left -= 0.05;
                }
                app.key(key, Press::Up);
            }
            Some("type") => {
                for letter in line[5..].chars() {
                    app.key(&letter.to_string(), Press::Down);
                }
            }
            Some("speed") => {
                let (many, time) = wait(&mut app, &mut g, 0.01);
                println!("{many} pictures, {:.1} ms each", time.as_secs_f32() * 1000. / many.max(1) as f32);
            }
            Some(first) => {
                for key in std::iter::once(first).chain(words) {
                    app.key(key, Press::Down);
                    wait(&mut app, &mut g, 0.08);
                    app.key(key, Press::Up);
                    wait(&mut app, &mut g, 0.08);
                }
            }
            None => {}
        }
    }
}
