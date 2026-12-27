//! What is told to the player and what it says. The player itself is Android's (`Tv.java`),
//! or in a window a pretended one (`main.rs`). Both sides speak JSON.

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

#[derive(Debug, Serialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Order {
    Load { url: String, headers: HashMap<String, String>, at: u64, audio: String, text: String },
    Play,
    Pause,
    Seek { ms: u64 },
    Speed { to: f32 },
    Audio { id: String },
    /// An empty one: none.
    Text { id: String },
    /// The buttons came or went: the film's own subtitles make room. `on`: small copies of the
    /// film's picture are wanted, for the glass over it.
    Frames { on: bool, out: bool },
    Stop,
    /// A new version of the app: Android asks, and puts it in.
    Install { file: String },
    /// Back to the television's own home.
    Leave,
    /// What is being watched, for Android's own list: home screens show it.
    Going { all: Vec<Going> },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Going {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub sub: String,
    pub picture: String,
    pub other: String,
    pub at: u64,
    pub len: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub on: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Said {
    State { playing: bool, waiting: bool },
    Pos { ms: u64, len: u64, ready: u64 },
    Tracks { audio: Vec<Track>, text: Vec<Track> },
    Ended,
    Failed { why: String },
    Key { name: String },
    /// One of those was chosen on the home screen.
    Open { kind: String, id: String },
    /// Android didn't put the new version in.
    Kept { why: String },
    /// The app was left: nothing plays unseen.
    Away,
}

type Way = Box<dyn Fn(String) + Send + Sync>;
static WAY: OnceLock<Way> = OnceLock::new();

pub fn install(way: impl Fn(String) + Send + Sync + 'static) {
    let _ = WAY.set(Box::new(way));
}

pub fn tell(order: Order) {
    if let (Some(way), Ok(words)) = (WAY.get(), serde_json::to_string(&order)) {
        way(words);
    }
}
