//! Where a film can come from: every add-on's answers in one order, and the one that plays by itself.

use crate::{
    app::{Page, Tv, later},
    core,
    draw::busy,
    play::is_live,
    stream_badges,
};
use std::time::Duration;
use stremio_core::{
    models::common::Loadable,
    types::{
        addon::{Descriptor, ResourceRequest},
        resource::{Stream, StreamSource},
    },
};
use tvkit::*;

pub struct Src {
    pub stream: Stream,
    pub request: ResourceRequest,
    pub url: String,
    pub badges: stream_badges::Source,
    pub from: String,
    pub words: String,
    /// It would play, as far as one can tell before.
    pub good: bool,
}

impl Tv {
    pub fn fill_sources(&mut self) {
        let video = self.sources_for.clone();
        let Some((found, loading, torrents)) = core::read(|tv| {
            let film = &tv.film;
            let ours = film.selected.as_ref().and_then(|selected| selected.stream_path.as_ref()).is_some_and(|path| path.id == video);
            if !ours {
                return (vec![], 1, 0);
            }
            let mut found = Vec::new();
            let (mut loading, mut torrents) = (0, 0);
            for page in film.meta_streams.iter().chain(&film.streams) {
                let streams = match &page.content {
                    Some(Loadable::Ready(streams)) => streams,
                    Some(Loadable::Loading) => {
                        loading += 1;
                        continue;
                    }
                    _ => continue,
                };
                torrents += read(streams, &page.request, &tv.ctx.profile.addons, &mut found);
            }
            (found, loading, torrents)
        }) else {
            return;
        };
        self.loading = loading;
        self.torrents = torrents;
        let on = self.sources.get(self.source).map(|source| source.url.clone());
        self.sources = self.best_first(found);
        self.source = on.filter(|_| self.source > 0).and_then(|url| self.sources.iter().position(|source| source.url == url)).unwrap_or(0);
        self.try_to_play();
    }

    /// The best first, as far as one can tell from what is written about them.
    fn best_first(&self, mut found: Vec<Src>) -> Vec<Src> {
        for source in &mut found {
            let badges = &source.badges;
            // (The Shield's chip doesn't know AV1: it would be a slide show.)
            let too_new = badges.badges.iter().any(|badge| badge == "AV1");
            source.good = !badges.plain && badges.state != stream_badges::State::Waiting && !too_new;
        }
        let ranked = stream_ranking::rank_streams(
            found.iter().enumerate().map(|(place, source)| stream_ranking::RankInput {
                id: place.to_string(),
                name: source.stream.name.clone().unwrap_or_default(),
                description: source.stream.description.clone().unwrap_or_default(),
                addon: source.from.clone(),
                original_index: place,
                size_bytes: source.stream.behavior_hints.video_size,
                seeders: None,
                debrid: match source.badges.state {
                    stream_badges::State::Ready => Some(stream_ranking::DebridAvailability::Cached),
                    stream_badges::State::Waiting => Some(stream_ranking::DebridAvailability::Uncached),
                    _ => None,
                },
            }),
            stream_ranking::RankingMode::Smart,
            true,
        );
        let mut order: Vec<(bool, usize)> = ranked.iter().map(|one| (one.filtered, one.input.original_index)).collect();
        // The same kind as the episode before, then the good ones.
        let group = self.last_group.as_ref();
        // (This box was found to be too slow for it.)
        let av1_last = self.set.av1_last;
        order.sort_by_key(|(filtered, place)| {
            let source = &found[*place];
            let same = group.is_some_and(|(base, group)| {
                source.request.base.as_str() == base && source.stream.behavior_hints.binge_group.as_ref() == Some(group)
            });
            (!(same && source.good), !source.good, av1_last && source.is_av1(), *filtered)
        });
        let mut found: Vec<Option<Src>> = found.into_iter().map(Some).collect();
        order.iter().filter_map(|(_, place)| found[*place].take()).collect()
    }

    /// The episode after this one: its sources are asked for now, and the link that will be used is followed once, so
    /// that it begins at once when its turn comes.
    pub fn ask_for_next(&mut self) {
        let next = match self.play.queue.front() {
            // (A show from a playlist goes on wherever it was left, and that isn't known here.)
            Some(one) if one.video.is_none() && one.kind != "movie" => None,
            Some(one) => Some((one.kind.clone(), one.video.clone().unwrap_or_else(|| one.id.clone()))),
            None => core::read(|tv| tv.player.next_video.as_ref().map(|video| video.id.clone())).flatten().map(|video| (self.film.kind.clone(), video)),
        };
        let Some((kind, video)) = next else { return };
        crate::env::spawn(async move {
            let began = std::time::Instant::now();
            let answers = core::ask_early(&kind, &video).await;
            later(move |tv| {
                if tv.page != Page::Playing {
                    return;
                }
                let mut found = Vec::new();
                core::read(|core| {
                    for (request, streams) in &answers {
                        read(streams, request, &core.ctx.profile.addons, &mut found);
                    }
                });
                let sources = found.len();
                let Some(best) = tv.best_first(found).into_iter().find(|source| source.good) else { return };
                let headers = best.stream.behavior_hints.proxy_headers.as_ref().map(|headers| headers.request.clone()).unwrap_or_default();
                crate::env::spawn(async move {
                    let there = crate::peeks::led_to(&best.url, &headers).await.is_some();
                    tracing::info!(sources, there, took_ms = began.elapsed().as_millis() as u64, "what comes next was asked for early");
                });
            });
        });
    }

    pub fn open_sources(&mut self) {
        self.auto = None;
        self.out = true;
        self.source = 0;
        if self.sources.is_empty() && self.loading == 0 {
            self.nothing();
        }
    }

    pub fn press_sources(&mut self, key: &str) {
        match key {
            "up" => self.source = self.source.saturating_sub(1),
            "down" => self.source = (self.source + 1).min(self.sources.len().saturating_sub(1)),
            "back" | "left" => {
                self.out = false;
                if self.page == Page::Title {
                    self.film.picked = false;
                    self.fill_film();
                }
            }
            "ok" if self.source < self.sources.len() => {
                self.tried.clear();
                self.out = false;
                // (Another one in the middle of it goes on from here.)
                if self.page == Page::Playing && self.play.len > 0 {
                    self.film.at = self.play.clock();
                }
                self.start(self.source);
            }
            _ => {}
        }
    }

    pub fn play_when_ready(&mut self) {
        self.tried.clear();
        if !self.set.best {
            return self.open_sources();
        }
        self.auto = Some(now());
        self.wait_to_play();
        self.try_to_play();
    }

    pub fn wait_to_play(&mut self) {
        after("play", Duration::from_millis(400), |tv: &mut Self| {
            tv.try_to_play();
            if tv.auto.is_some() {
                tv.wait_to_play();
            }
        });
    }

    /// Not the very first that comes, unless it is as good as it gets: all have answered, or enough time went by.
    pub fn try_to_play(&mut self) {
        let Some(asked) = self.auto else { return };
        if self.film.video.is_empty() || self.sources_for != self.film.video {
            if self.film.answered && self.film.preview.is_none() {
                self.auto = None;
                cancel("play");
            }
            return;
        }
        let live = is_live(&self.film.kind);
        // (Of a channel's sources nobody says much: whichever comes.)
        let good = self.sources.iter().position(|source| (source.good || live) && !self.tried.contains(&source.url));
        let patient = since(asked) < Duration::from_secs(5);
        if self.loading > 0 && (patient || good.is_none()) && since(asked) < Duration::from_secs(35) {
            return;
        }
        self.auto = None;
        cancel("play");
        match good {
            Some(place) => self.start(place),
            None => {
                if self.page == Page::Playing {
                    self.stop();
                }
                self.fill_film();
                self.out = !self.sources.is_empty() && !live;
                self.nothing();
            }
        }
    }

    fn nothing(&mut self) {
        let words = if self.sources.is_empty() && self.torrents > 0 {
            "Only torrents were found. To play them, add a service such as TorBox to your add-ons."
        } else if self.sources.is_empty() && is_live(&self.film.kind) {
            "This channel isn’t available right now"
        } else if self.sources.is_empty() {
            "No Sources Found"
        } else {
            "No source is ready yet. Choose one from the list."
        };
        self.say(words);
    }
}

/// What can be played here of an add-on's answer. Gives back how many torrents were in it.
fn read(streams: &[Stream], request: &ResourceRequest, addons: &[Descriptor], found: &mut Vec<Src>) -> usize {
    let from = addons.iter().find(|addon| addon.transport_url == request.base).map(|addon| addon.manifest.name.clone()).unwrap_or_default();
    let mut torrents = 0;
    for stream in streams {
        match &stream.source {
            StreamSource::Url { url } if matches!(url.scheme(), "http" | "https") => found.push(Src {
                url: url.to_string(),
                badges: read_badges(stream),
                words: words_of(stream),
                stream: stream.clone(),
                request: request.clone(),
                from: from.clone(),
                good: true,
            }),
            StreamSource::Torrent { .. } => torrents += 1,
            _ => {}
        }
    }
    torrents
}

fn read_badges(stream: &Stream) -> stream_badges::Source {
    stream_badges::read(
        stream.name.as_deref().unwrap_or_default(),
        stream.description.as_deref().unwrap_or_default(),
        stream.behavior_hints.filename.as_deref().unwrap_or_default(),
        stream.behavior_hints.video_size,
    )
}

fn words_of(stream: &Stream) -> String {
    stream_badges::clean(stream.name.as_deref().unwrap_or_default()).replace('\n', " ").trim().to_owned()
}

impl Src {
    pub fn is_av1(&self) -> bool {
        self.badges.badges.iter().any(|badge| badge == "AV1")
    }

    /// What is written small under it.
    pub fn facts(&self) -> String {
        if self.badges.plain {
            return stream_badges::clean(self.stream.description.as_deref().unwrap_or_default()).replace('\n', " ");
        }
        let from = if self.badges.from.is_empty() { &self.from } else { &self.badges.from };
        let mut facts = self.badges.facts.clone();
        if !facts.contains(from) {
            facts.push(from.clone());
        }
        facts.join("  ·  ")
    }
}

// ------------------------------------------------------------------------------- how it looks

pub fn draw(tv: &Tv, g: &mut Gfx) {
    let out = g.spring("sources", 0, if tv.out { 1. } else { 0. }, 2.2, 0.88);
    if out < 0.01 {
        return;
    }
    g.rect(rect(0., 0., W, H), 0., black(0.42 * out.min(1.)));
    g.look();
    // As high as what is in it; it grows as more come.
    let (row, head) = (124., 112.);
    let tall = g.glide("sources tall", 0, (head + 24. + row * (tv.sources.len() as f32).max(2.)).clamp(420., 1000.), 3.);
    let to = rect(W - 940. * out, (H - tall) / 2., 900., tall);
    g.glass(to, Glass { menu: true, radius: 52., ..Default::default() });
    g.text("Sources", to.x + 48., to.y + 62., font(40., 700));
    let say = match (tv.sources.len(), tv.loading) {
        (_, 1..) => "Searching…".to_owned(),
        (0, _) => String::new(),
        (many, _) => format!("{many} found"),
    };
    g.text(&say, to.x + to.w - 48., to.y + 64., font(26., 500).right().color(white(0.6)));
    if tv.sources.is_empty() {
        busy(g, to.cx(), to.cy());
        return;
    }
    let top = to.y + head;
    let tall = to.h - 136.;
    let most = (tv.sources.len() as f32 * row - tall).max(0.);
    let slide = g.glide("source slide", 0, (tv.source as f32 * row - tall / 2. + row / 2.).clamp(0., most), 2.6);
    let mark = g.spring("source at", 0, tv.source as f32 * row, 3.2, 0.88) - slide + top;
    g.clip(Some(rect(to.x, top - 6., to.w, tall + 6.)));
    let pill = rect(to.x + 24., mark + 4., to.w - 48., row - 8.);
    g.rect(pill, 28., white(0.95));
    for (i, source) in tv.sources.iter().enumerate() {
        let y = top + i as f32 * row - slide;
        if y > to.y + to.h || y + row < top {
            continue;
        }
        let near = (1. - (y - mark).abs() / 80.).clamp(0., 1.);
        let ink = mix(WHITE, INK, near);
        let badges = &source.badges;
        let res = if badges.resolution.is_empty() { "–" } else { &badges.resolution };
        g.text(res, to.x + 56., y + row / 2., font(35., 800).color(ink));
        let x = to.x + 190.;
        let name = if badges.plain || badges.quality.is_empty() { &source.words } else { &badges.quality };
        let mut at = x + g.text(name, x, y + 42., font(28., 700).within(300., 1).color(ink)) + 16.;
        for badge in badges.badges.iter().take(5) {
            let face = font(21., 700).color(fade(ink, 0.86));
            let wide = g.wide(badge, face) + 24.;
            if at + wide > to.x + to.w - 120. {
                break;
            }
            g.rect(rect(at, y + 24.5, wide, 35.), 9., fade(ink, 0.15));
            g.text(badge, at + 12., y + 42.5, face);
            at += wide + 9.;
        }
        g.text(&source.facts(), x, y + 84., font(23., 500).within(590., 1).color(fade(ink, 0.64)));
        let (sign, strong) = match badges.state {
            crate::stream_badges::State::Ready => ("bolt", 0.95),
            crate::stream_badges::State::Waiting => ("wait", 0.5),
            _ => continue,
        };
        g.sign(sign, to.x + to.w - 74., y + row / 2., 36., fade(ink, strong));
    }
    g.clip(None);
}
