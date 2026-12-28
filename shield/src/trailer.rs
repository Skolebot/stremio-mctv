//! Trailers: without sound behind the big picture, and with it when somebody asks for one.

use crate::{
    app::{Page, Tab, Tv, Zone, later},
    env,
    player::{self, Order},
};
use std::time::Duration;
use stremio_core::types::resource::{MetaItemPreview, StreamSource};
use tvkit::{after, cancel, since};

/// So long somebody looks at a title before its trailer begins.
const REST: Duration = Duration::from_millis(3200);
/// The picture comes back over it before it stops.
const FADE: Duration = Duration::from_millis(650);

#[derive(Default)]
pub struct Trailer {
    /// YouTube's number of the one for what is looked at.
    wanted: String,
    /// The player was told about one.
    pub asked: bool,
    /// Its pictures are there.
    pub on: bool,
    /// With sound, over the whole screen.
    pub full: bool,
    pub paused: bool,
    /// It has been seen here: not again by itself.
    over: String,
}

/// YouTube's number of a title's trailer, or a link right to it.
pub fn of(preview: &MetaItemPreview) -> Option<String> {
    preview.trailer_streams.iter().find_map(|stream| match &stream.source {
        StreamSource::YouTube { yt_id } if yt_id.len() == 11 => Some(yt_id.clone()),
        StreamSource::Url { url } if matches!(url.scheme(), "http" | "https") => Some(url.to_string()),
        _ => None,
    })
}

impl Tv {
    /// What the trailer should be of now, if there is one.
    fn looked_at(&self) -> Option<String> {
        if !self.set.trailers || self.opening || self.side.is_some() || self.menu.is_some() || self.reader.is_some() || self.typing.is_some() || self.out || self.auto.is_some() {
            return None;
        }
        let id = match self.page {
            Page::Rows if matches!(self.tab, Tab::Home | Tab::Films | Tab::Series) && self.home.zone == Zone::Top => self.hero().map(|item| item.trailer.clone()),
            Page::Title if self.film.at_top() => Some(self.film.trailer.clone()),
            _ => None,
        };
        id.filter(|id| !id.is_empty() && *id != self.trailer.over)
    }

    /// With every picture: begins the one that belongs here, after a while, and ends the one that doesn't.
    pub fn mind_trailer(&mut self) {
        if self.trailer.full || self.page == Page::Playing {
            return;
        }
        let id = self.looked_at().unwrap_or_default();
        if id == self.trailer.wanted {
            return;
        }
        self.stop_trailer();
        if id.is_empty() {
            return;
        }
        self.trailer.wanted = id.clone();
        after("trailer", REST, move |_: &mut Self| {
            env::spawn(async move {
                let found = crate::trailer_links::find(&id).await;
                later(move |tv| {
                    if tv.trailer.wanted != id || tv.trailer.full {
                        return;
                    }
                    let Some(found) = found else {
                        tv.trailer.over = id;
                        return;
                    };
                    cancel("trailer stop");
                    tv.trailer.asked = true;
                    player::tell(Order::Trailer { video: found.video, audio: found.audio.unwrap_or_default(), sound: false });
                });
            });
        });
    }

    /// Somebody wants to see it.
    pub fn play_trailer(&mut self) {
        let id = self.film.trailer.clone();
        self.stop_trailer();
        self.trailer.full = true;
        self.trailer.paused = false;
        self.trailer.wanted = id.clone();
        env::spawn(async move {
            let found = crate::trailer_links::find(&id).await;
            later(move |tv| {
                if tv.trailer.wanted != id || !tv.trailer.full {
                    return;
                }
                let Some(found) = found else {
                    tv.stop_trailer();
                    return tv.say("The trailer isn’t available right now");
                };
                cancel("trailer stop");
                tv.trailer.asked = true;
                player::tell(Order::Trailer { video: found.video, audio: found.audio.unwrap_or_default(), sound: true });
            });
        });
    }

    pub fn press_trailer(&mut self, key: &str) {
        match key {
            "ok" if self.trailer.on => {
                self.trailer.paused = !self.trailer.paused;
                player::tell(if self.trailer.paused { Order::Pause } else { Order::Play });
            }
            "back" => {
                self.trailer.over = self.trailer.wanted.clone();
                self.stop_trailer();
            }
            _ => {}
        }
    }

    pub fn trailer_said(&mut self, on: bool) {
        if !self.trailer.asked {
            return;
        }
        if on {
            self.trailer.on = true;
            if self.set.glass && !self.trailer.full {
                player::tell(Order::Frames { on: true, out: false });
            }
            return;
        }
        // (It's over, or didn't come. The next of the big ones then.)
        if !self.trailer.on {
            crate::trailer_links::forget(&self.trailer.wanted);
        }
        let by_itself = self.trailer.on && !self.trailer.full && self.page == Page::Rows;
        self.trailer.over = self.trailer.wanted.clone();
        self.stop_trailer();
        if by_itself {
            self.turn_on();
        }
    }

    /// The picture comes back, and then it stops.
    pub fn stop_trailer(&mut self) {
        cancel("trailer");
        self.trailer.wanted.clear();
        self.trailer.full = false;
        self.trailer.on = false;
        if self.trailer.asked {
            after("trailer stop", FADE, |tv: &mut Self| {
                if tv.trailer.asked && tv.page != Page::Playing {
                    tv.trailer.asked = false;
                    player::tell(Order::Stop);
                }
            });
        }
    }

    /// A film begins: it takes the player over.
    pub fn trailer_gone(&mut self) {
        cancel("trailer");
        cancel("trailer stop");
        self.trailer = Trailer { over: std::mem::take(&mut self.trailer.over), ..Trailer::default() };
    }

    /// The big pictures wait while one of their trailers plays.
    pub fn trailer_plays(&self) -> bool {
        self.trailer.on || (!self.trailer.wanted.is_empty() && since(self.home.turned) < REST + Duration::from_secs(8))
    }
}
