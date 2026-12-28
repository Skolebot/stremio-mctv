//! What is told to the player and what it says. The player itself is Android's (`Tv.java`),
//! or in a window a pretended one (`main.rs`). Both sides speak JSON.

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

#[derive(Debug, Serialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Order {
    /// `live`: it has no end, and begins where it is now. `rate`: the television may change to as many pictures a second as
    /// the film has.
    Load { url: String, headers: HashMap<String, String>, at: u64, audio: String, text: String, live: bool, rate: bool, voices: bool, night: bool },
    Play,
    Pause,
    Seek { ms: u64 },
    /// While it's on, places come quickly one after the other: the nearest whole picture is enough.
    Scrub { on: bool },
    Speed { to: f32 },
    Audio { id: String },
    /// An empty one: none.
    Text { id: String },
    /// The film's own subtitles: so many milliseconds later than they are (below zero: earlier), and how large (1 is usual).
    Words { late: i64, size: f32 },
    /// Louder voices; loud things quieter and quiet ones louder.
    Sound { voices: bool, night: bool },
    /// The buttons came or went. `on`: small copies of the film's picture are wanted, for the glass over it. `up`: so far
    /// the film's own subtitles make room, of the screen's height; one and more, and they are gone.
    Frames { on: bool, up: f32 },
    /// Ends whatever plays, a trailer too.
    Stop,
    /// A trailer below the page, over all of the screen. `audio` is empty when it's in `video`; without `sound` nobody hears it.
    Trailer { video: String, audio: String, sound: bool },
    /// One picture of the film, a small Matroska file with only that in it: it comes back drawn (`app::peeked`).
    Peek { file: String, id: u64 },
    /// The remote has moved: "up", "ok" and so on. Android has soft sounds for that.
    Click { way: String },
    /// Somebody wants to speak instead of typing.
    Listen,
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
    /// When it was last watched, in milliseconds.
    pub when: i64,
    /// New episodes are out.
    pub fresh: bool,
    pub season: u32,
    pub episode: u32,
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
    /// What the picture is: how large, "HDR10", "HLG", "Dolby Vision" or nothing, and how many a second. `soft`: this
    /// box has no chip for it, and a program is too slow.
    Picture {
        w: u32,
        h: u32,
        hdr: String,
        rate: f32,
        #[serde(default)]
        soft: bool,
    },
    /// Whether the sound goes to the receiver as it is. It knows only one speed then.
    Sound { direct: bool },
    Ended,
    Failed { why: String },
    /// A trailer's first picture is there; or it's over, or didn't come.
    Trailer { on: bool },
    /// Of a remote or the Assistant: playpause play pause stop forward rewind next previous channelup channeldown captions info guide search
    Key { name: String },
    /// The Assistant was told where to go.
    Seek { ms: u64 },
    /// Whether this television can listen at all. (Said once, at the start.)
    Mic { there: bool },
    /// What was said into the remote; empty if nothing was.
    Spoken { words: String },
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
