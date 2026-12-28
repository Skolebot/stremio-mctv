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
    use tvkit::{headless, now as clock, since as passed_since};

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
        /// How long the real film is, if it is one.
        len: Option<u64>,
    }

    /// How long every film is here. (`TV_LEN`; the lab's own is three minutes long, and so are its chapters.)
    fn length() -> u64 {
        std::env::var("TV_LEN").ok().and_then(|len| len.parse().ok()).unwrap_or(1_440_000)
    }

    const NO_NET: &str = r#"{"t":"failed","why":"ERROR_CODE_IO_NETWORK_CONNECTION_FAILED HttpDataSourceException"}"#;

    /// With `TV_NET` a film breaks off when the lab's server is gone, as one does without the internet.
    fn there() -> bool {
        std::env::var("TV_NET").is_err() || std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], 7001).into(), Duration::from_millis(200)).is_ok()
    }

    fn tracks(now: &Pretend) {
        if now.len.is_some() {
            let track = |id: &str, lang: &str, label: &str, on: &str| json!({"id": id, "lang": lang, "label": label, "on": id == on});
            stremio_tv::said(&json!({"t": "tracks", "audio": [track("0:0", "en", "5.1", &now.audio)], "text": [track("2:0", "en", "", &now.text)]}).to_string());
            return;
        }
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
        let small = |file: &String| Some(image::open(file).ok()?.resize_exact(480, 270, image::imageops::FilterType::Triangle).into_rgba8().into_raw());
        let films: Arc<Vec<Vec<u8>>> = Arc::new(headless::scenes().iter().filter_map(small).collect());
        let wanted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (watch, watched) = (films.clone(), wanted.clone());
        let teller = state.clone();
        stremio_tv::install_player(move |words| {
            let order: Value = serde_json::from_str(&words).unwrap();
            let kind = order["do"].as_str().unwrap_or_default();
            println!("ORDER {kind}");
            let mut now = teller.lock().unwrap();
            let passed = now.since.map_or(0., |since| passed_since(since).as_secs_f64() * 1000. * now.speed);
            now.ms += passed as u64;
            now.since = now.going.then(clock);
            match kind {
                "load" => {
                    if order["url"].as_str().is_some_and(|url| url.contains("dead")) {
                        stremio_tv::said(r#"{"t":"failed","why":"pretended"}"#);
                        return;
                    }
                    if !there() {
                        stremio_tv::said(NO_NET);
                        return;
                    }
                    // (TV_AT: every film begins there, whatever is asked.)
                    let at = std::env::var("TV_AT").ok().and_then(|at| at.parse().ok()).or_else(|| order["at"].as_u64()).unwrap_or(0);
                    *now = Pretend { on: true, going: true, ms: at, since: Some(clock()), speed: 1., text: String::new(), audio: "0:0".into(), live: false, len: None };
                    if order["live"] == true {
                        now.live = true;
                    }
                    // (A real film: "reel=name" in its link.)
                    let reel = std::env::var("TV_REEL").ok().zip(order["url"].as_str().and_then(|url| url.split("reel=").nth(1)).map(|name| name.split('&').next().unwrap_or(name).to_owned()));
                    let reel = reel.map(|(all, name)| std::path::Path::new(&all).join(name)).filter(|reel| reel.exists());
                    now.len = reel.as_ref().and_then(|reel| std::fs::read_to_string(reel.join("len")).ok()).and_then(|len| len.trim().parse().ok());
                    let real = reel.is_some();
                    *headless::REEL.lock().unwrap() = reel;
                    stremio_tv::said(r#"{"t":"state","playing":true,"waiting":false}"#);
                    stremio_tv::said(if real { r#"{"t":"picture","w":1920,"h":1080,"hdr":"","rate":24}"# } else { r#"{"t":"picture","w":3840,"h":2160,"hdr":"Dolby Vision","rate":23.976}"# });
                    tracks(&now);
                }
                "trailer" => {
                    *headless::REEL.lock().unwrap() = None;
                    *now = Pretend { on: order["sound"] == true, going: true, since: Some(clock()), speed: 1., ..Pretend::default() };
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
                    if real && headless::REEL.lock().unwrap().is_some() {
                        // (Its own picture.)
                        let file = file.to_owned();
                        std::thread::spawn(move || {
                            let made = std::process::Command::new("ffmpeg")
                                .args(["-v", "error", "-i", &file, "-frames:v", "1", "-vf", "scale=384:216:force_original_aspect_ratio=increase,crop=384:216", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                                .output();
                            let _ = std::fs::remove_file(&file);
                            match made {
                                Ok(made) if made.stdout.len() == 384 * 216 * 4 => stremio_tv::peeked(id, 384, 216, made.stdout),
                                _ => stremio_tv::peeked(id, 0, 0, vec![]),
                            }
                        });
                        return;
                    }
                    let _ = std::fs::remove_file(file);
                    let art = std::env::var("TV_ART").unwrap_or_else(|_| "/tmp/sn/art".into());
                    // (A whole picture every two seconds, as the lab's film has.)
                    let scenes = headless::scenes();
                    let file = if scenes.len() > 1 { scenes[((id & 0xFFFF_FFFF) * 2000 / headless::SCENE) as usize % scenes.len()].clone() } else { format!("{art}/b{}.jpg", id % 12) };
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(60));
                        match image::open(file) {
                            Ok(picture) if real => stremio_tv::peeked(id, 384, 216, picture.resize_exact(384, 216, image::imageops::FilterType::Triangle).into_rgba8().into_raw()),
                            _ => stremio_tv::peeked(id, 0, 0, vec![]),
                        }
                    });
                }
                "listen" => stremio_tv::said(r#"{"t":"spoken","words":"harbor"}"#),
                "play" | "pause" => {
                    now.going = kind == "play";
                    now.since = now.going.then(clock);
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
                    wanted.store(order["on"] == true, std::sync::atomic::Ordering::Relaxed);
                    let scene = (headless::FILM_AT.load(std::sync::atomic::Ordering::Relaxed) / headless::SCENE) as usize;
                    if order["on"] == true && let Some(picture) = headless::on_reel(true).and_then(|(_, file)| image::open(file).ok()) {
                        stremio_tv::frame(480, 270, picture.into_rgba8().into_raw());
                    } else if order["on"] == true && !films.is_empty() {
                        stremio_tv::frame(480, 270, films[scene % films.len()].clone());
                    }
                }
                "stop" => {
                    *now = Pretend::default();
                    *headless::REEL.lock().unwrap() = None;
                }
                _ => {}
            }
        });
        let ticker = state;
        // Where the film is, for its picture and for the small copy under the glass.
        let film_at = ticker.clone();
        std::thread::spawn(move || {
            let mut before = usize::MAX;
            let mut shown = u64::MAX;
            loop {
                std::thread::sleep(Duration::from_millis(5));
                let ms = film_at.lock().map(|now| now.ms + now.since.map_or(0., |since| passed_since(since).as_secs_f64() * 1000. * now.speed) as u64).unwrap_or(0);
                headless::FILM_AT.store(ms, std::sync::atomic::Ordering::Relaxed);
                let scene = (ms / headless::SCENE) as usize;
                if let Some((number, file)) = headless::on_reel(true) {
                    if number != shown && watched.load(std::sync::atomic::Ordering::Relaxed) && let Ok(picture) = image::open(file) {
                        stremio_tv::frame(480, 270, picture.into_rgba8().into_raw());
                        shown = number;
                    }
                    continue;
                }
                if scene != before && watch.len() > 1 && watched.load(std::sync::atomic::Ordering::Relaxed) {
                    stremio_tv::frame(480, 270, watch[scene % watch.len()].clone());
                }
                before = scene;
            }
        });
        std::thread::spawn(move || {
            let len = length();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let mut now = ticker.lock().unwrap();
                if now.on && now.live {
                    drop(now);
                    stremio_tv::said(r#"{"t":"pos","ms":0,"len":0,"ready":0}"#);
                } else if now.on && !there() {
                    *now = Pretend::default();
                    drop(now);
                    stremio_tv::said(NO_NET);
                } else if now.on {
                    let len = now.len.unwrap_or(len);
                    let ms = now.ms + now.since.map_or(0., |since| passed_since(since).as_secs_f64() * 1000. * now.speed) as u64;
                    let ends = ms >= len && now.going;
                    if ends {
                        (now.ms, now.since, now.going) = (len, None, false);
                    }
                    drop(now);
                    stremio_tv::said(&json!({"t": "pos", "ms": ms.min(len), "len": len, "ready": (ms + len / 10).min(len)}).to_string());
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
