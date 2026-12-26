//! The home screen without a television: `home-try FOLDER-FOR-PICTURES < steps`, with invented apps.

fn main() {
    #[cfg(not(target_os = "android"))]
    pretend::main();
}

#[cfg(not(target_os = "android"))]
mod pretend {
    use serde_json::{Value, json};

    const APPS: [&str; 17] = ["Stremio TV", "Harbor", "Tides", "Lanterns", "Orbit", "Paper Fox", "Meridian", "Radio Nord", "Kitchen", "Atlas", "Chess", "Weather", "Photos", "Files", "Runner", "Pinball", "Salt"];

    fn banner(i: usize) -> Vec<u8> {
        let (w, h) = (500usize, 300usize);
        let hue = |k: f32| (((i as f32 * 0.37 + k) * std::f32::consts::TAU).sin() * 0.5 + 0.5) * 0.8 + 0.1;
        let (a, b) = ([hue(0.), hue(0.33), hue(0.66)], [hue(0.2) * 0.4, hue(0.5) * 0.4, hue(0.9) * 0.5]);
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let t = y as f32 / h as f32;
                let (dx, dy) = (x as f32 - 250., y as f32 - 150.);
                let sign = match i % 4 {
                    0 => dx > -45. && dx + dy.abs() * 1.1 < 55.,
                    1 => (dx * dx + dy * dy).sqrt() < 62.,
                    2 => dx.abs() + dy.abs() < 72.,
                    _ => dx.abs() < 58. && dy.abs() < 58. && !(dx.abs() < 26. && dy.abs() < 26.),
                };
                for c in 0..3 {
                    out.push(if sign { 250 } else { ((a[c] * (1. - t) + b[c] * t) * 255.) as u8 });
                }
                out.push(255);
            }
        }
        out
    }

    pub fn main() {
        let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
        let art = std::env::var("ART").unwrap_or_default();
        let home = std::env::var("HOME_KEPT").unwrap_or_else(|_| "/tmp/tv-home".into());
        tv_home::install(home.into(), move |words| {
            let order: Value = serde_json::from_str(&words).unwrap();
            match order["do"].as_str().unwrap_or_default() {
                "apps" => {
                    let all: Vec<Value> = APPS.iter().enumerate().map(|(i, name)| json!({"id": if i == 0 { "lab.app0.skolebot.stremiotv".to_owned() } else { format!("lab.app{i}") }, "name": name, "tv": i < 12})).collect();
                    tv_home::said(&json!({"t": "apps", "all": all}).to_string());
                    tv_home::said(r#"{"t":"clock","time":"20:47","date":"Saturday 26 December"}"#);
                    tv_home::said(r#"{"t":"net","kind":"wifi"}"#);
                }
                "shelf" => {
                    let names = ["Night Shift", "Winter Station", "Low Tide", "Crimson Season", "The Long Quiet", "Rooftops", "Paper Boats"];
                    let all: Vec<Value> = names
                        .iter()
                        .enumerate()
                        .map(|(i, name)| json!({"app": "lab.app0.skolebot.stremiotv", "title": name, "picture": format!("{art}/b{i}.jpg"), "link": format!("x{i}"), "progress": if i < 2 { 0.4 } else { 0. }}))
                        .collect();
                    tv_home::said(&json!({"t": "shelf", "all": all, "allowed": true}).to_string());
                }
                "picture" => {
                    let (key, from) = (order["key"].as_str().unwrap().to_owned(), order["from"].as_str().unwrap().to_owned());
                    if let Some(i) = from.strip_prefix("lab.app").and_then(|i| i.split('.').next()?.parse().ok()) {
                        tv_home::picture(key, 500, 300, banner(i));
                    } else if let Ok(picture) = image::open(&from) {
                        let picture = picture.resize_to_fill(480, 270, image::imageops::FilterType::Triangle).into_rgba8();
                        tv_home::picture(key, 480, 270, picture.into_raw());
                    } else {
                        tv_home::said(&json!({"t": "nopicture", "key": key}).to_string());
                    }
                }
                _ => println!("ORDER {words}"),
            }
        });
        tvkit::headless::run(|_| Box::new(tv_home::Home::new()), folder.as_ref());
    }
}
