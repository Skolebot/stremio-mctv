//! The TV app in a window with a pretended player, to look at it without a television.
//! `TV_HOME`: where it keeps things. `TV_FILM`: a picture that stands for the film.

fn main() {
    #[cfg(not(target_os = "android"))]
    window::main();
}

#[cfg(not(target_os = "android"))]
mod window {
    use serde_json::{Value, json};
    use slint::ComponentHandle;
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
        tracing_subscriber::fmt().init();
        let state = Arc::new(Mutex::new(Pretend::default()));
        let film = std::env::var("TV_FILM").ok().and_then(|file| image::open(file).ok()).map(|picture| {
            let small = picture.resize_exact(480, 270, image::imageops::FilterType::Triangle).into_rgba8();
            slint::SharedPixelBuffer::clone_from_slice(small.as_raw(), 480, 270)
        });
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
                    *now = Pretend { on: true, going: true, ms: order["at"].as_u64().unwrap_or(0), since: Some(Instant::now()), speed: 1., text: String::new(), audio: "0:0".into() };
                    stremio_tv::said(r#"{"t":"state","playing":true,"waiting":false}"#);
                    tracks(&now);
                }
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
                        stremio_tv::frame(film);
                    }
                }
                "stop" => *now = Pretend::default(),
                "leave" => std::process::exit(0),
                _ => {}
            }
        });
        let home = std::env::var("TV_HOME").unwrap_or_else(|_| "/tmp/stremio-tv".into());
        let ui = stremio_tv::run(home.into()).expect("a window");
        ui.set_fake_film(true);
        let ticker = state;
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let now = ticker.lock().unwrap();
                if now.on {
                    let ms = now.ms + now.since.map_or(0., |since| since.elapsed().as_secs_f64() * 1000. * now.speed) as u64;
                    let end = ms >= LEN;
                    drop(now);
                    stremio_tv::said(&json!({"t": "pos", "ms": ms.min(LEN), "len": LEN, "ready": (ms + 90_000).min(LEN)}).to_string());
                    if end {
                        ticker.lock().unwrap().on = false;
                        stremio_tv::said(r#"{"t":"ended"}"#);
                    }
                }
            }
        });
        ui.run().expect("it runs");
    }
}
