//! The TV app without a screen and with a pretended player: `tv-try FOLDER-FOR-PICTURES < steps`.
//! `TV_HOME`: where it keeps things. `TV_FILM`: a picture that stands for the film. `TV_AT`: where every film begins.

fn main() {
    #[cfg(not(target_os = "android"))]
    pretend::main();
}

#[cfg(not(target_os = "android"))]
mod pretend {
    use serde_json::{Value, json};
    use std::{
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    #[derive(Default)]
    struct Pretend {
        on: bool,
        going: bool,
        ms: u64,
        since: Option<Instant>,
        speed: f64,
        text: String,
        audio: String,
        live: bool,
    }

    const LEN: u64 = 1_440_000;

    fn tracks(now: &Pretend) {
        let track = |id: &str, lang: &str, label: &str, on: &str| json!({"id": id, "lang": lang, "label": label, "on": id == on});
        stremio_tv::said(
            &json!({"t": "tracks",
                "audio": [track("0:0", "ja", "Stereo", &now.audio), track("1:0", "en", "5.1", &now.audio)],
                "text": [track("2:0", "en", "", &now.text), track("3:0", "en", "Signs & Songs", &now.text)]})
            .to_string(),
        );
    }

    pub fn main() {
        tracing_subscriber::fmt().with_writer(std::io::stderr).init();
        let state = Arc::new(Mutex::new(Pretend::default()));
        let film = std::env::var("TV_FILM").ok().and_then(|file| image::open(file).ok()).map(|picture| picture.resize_exact(480, 270, image::imageops::FilterType::Triangle).into_rgba8().into_raw());
        let teller = state.clone();
        stremio_tv::install_player(move |words| {
            let order: Value = serde_json::from_str(&words).unwrap();
            let kind = order["do"].as_str().unwrap_or_default();
            println!("ORDER {kind}");
            let mut now = teller.lock().unwrap();
            let passed = now.since.map_or(0., |since| since.elapsed().as_secs_f64() * 1000. * now.speed);
            now.ms += passed as u64;
            now.since = now.going.then(Instant::now);
            match kind {
                "load" => {
                    if order["url"].as_str().is_some_and(|url| url.contains("dead")) {
                        stremio_tv::said(r#"{"t":"failed","why":"pretended"}"#);
                        return;
                    }
                    // (TV_AT: every film begins there, whatever is asked.)
                    let at = std::env::var("TV_AT").ok().and_then(|at| at.parse().ok()).or_else(|| order["at"].as_u64()).unwrap_or(0);
                    *now = Pretend { on: true, going: true, ms: at, since: Some(Instant::now()), speed: 1., text: String::new(), audio: "0:0".into(), live: false };
                    if order["live"] == true {
                        now.live = true;
                    }
                    stremio_tv::said(r#"{"t":"state","playing":true,"waiting":false}"#);
                    stremio_tv::said(r#"{"t":"picture","w":3840,"h":2160,"hdr":"Dolby Vision","rate":23.976}"#);
                    tracks(&now);
                }
                "trailer" => {
                    *now = Pretend { on: order["sound"] == true, going: true, since: Some(Instant::now()), speed: 1., ..Pretend::default() };
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_millis(400));
                        stremio_tv::said(r#"{"t":"trailer","on":true}"#);
                    });
                }
                "peek" => {
                    let id = order["id"].as_u64().unwrap_or(0);
                    let file = order["file"].as_str().unwrap_or_default();
                    // (Is it really a film's picture? Then one of the lab's stands for it.)
                    let real = std::fs::read(file).is_ok_and(|bytes| bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
                    let _ = std::fs::remove_file(file);
                    let art = std::env::var("TV_ART").unwrap_or_else(|_| "/tmp/sn/art".into());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(60));
                        match image::open(format!("{art}/b{}.jpg", id % 12)) {
                            Ok(picture) if real => stremio_tv::peeked(id, 384, 216, picture.resize_exact(384, 216, image::imageops::FilterType::Triangle).into_rgba8().into_raw()),
                            _ => stremio_tv::peeked(id, 0, 0, vec![]),
                        }
                    });
                }
                "listen" => stremio_tv::said(r#"{"t":"spoken","words":"harbor"}"#),
                "play" | "pause" => {
                    now.going = kind == "play";
                    now.since = now.going.then(Instant::now);
                    stremio_tv::said(&json!({"t": "state", "playing": now.going, "waiting": false}).to_string());
                }
                "seek" => now.ms = order["ms"].as_u64().unwrap_or(0),
                "speed" => now.speed = order["to"].as_f64().unwrap_or(1.),
                "text" => {
                    now.text = order["id"].as_str().unwrap_or_default().to_owned();
                    tracks(&now);
                }
                "audio" => {
                    now.audio = order["id"].as_str().unwrap_or_default().to_owned();
                    tracks(&now);
                }
                "frames" => {
                    if let Some(film) = film.clone().filter(|_| order["on"] == true) {
                        stremio_tv::frame(480, 270, film);
                    }
                }
                "stop" => *now = Pretend::default(),
                _ => {}
            }
        });
        let ticker = state;
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let mut now = ticker.lock().unwrap();
                if now.on && now.live {
                    drop(now);
                    stremio_tv::said(r#"{"t":"pos","ms":0,"len":0,"ready":0}"#);
                } else if now.on {
                    let ms = now.ms + now.since.map_or(0., |since| since.elapsed().as_secs_f64() * 1000. * now.speed) as u64;
                    let ends = ms >= LEN && now.going;
                    if ends {
                        (now.ms, now.since, now.going) = (LEN, None, false);
                    }
                    drop(now);
                    stremio_tv::said(&json!({"t": "pos", "ms": ms.min(LEN), "len": LEN, "ready": (ms + 90_000).min(LEN)}).to_string());
                    if ends {
                        stremio_tv::said(r#"{"t":"ended"}"#);
                    }
                }
            }
        });
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            stremio_tv::said(r#"{"t":"mic","there":true}"#);
        });
        let home = std::env::var("TV_HOME").unwrap_or_else(|_| "/tmp/stremio-tv".into());
        let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
        tvkit::headless::run(|_| stremio_tv::begin(home.into()), folder.as_ref());
    }
}
