//! When a source doesn't come, or breaks off: the same one with a fresh link, or else the next
//! one like it, as you would do it by hand. After a few of them it's your turn.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use core_env::DesktopEnv;
use slint::{Model, SharedString, Timer};
use stremio_core::{
    models::player::Selected,
    runtime::{Runtime, RuntimeAction, msg::Action},
    types::resource::{Stream, StreamSource},
};

use crate::{
    MainWindow, NavigationController, StreamLink,
    app_model::{AppModel, AppModelField},
    playback::PlaybackSelections,
};

/// So many sources are tried before you're asked: the one you picked, and those after it.
const TRIED: usize = 4;
/// And so many when a server says that it's asked too much already.
const TRIED_WHEN_BUSY: usize = 2;
/// One that played for this long was no failure: the count starts all over.
const PLAYED: Duration = Duration::from_secs(3 * 60);
/// Links are made for a while only. A list that's older than this is asked for again.
const GOOD_FOR: Duration = Duration::from_secs(5 * 60);
/// Add-ons that ask many others take their time.
const PATIENCE: Duration = Duration::from_secs(25);
/// A source that isn't there after this gets company: the next one like it is asked as well.
const SLOW: Duration = Duration::from_secs(7);
const LOOK: Duration = Duration::from_millis(300);

const READY: i32 = 1;
const WAITING: i32 = 2;
const PEERS: i32 = 3;

thread_local! {
    /// When the list of sources came.
    static LIST_CAME: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(crate) fn list_came() {
    LIST_CAME.set(Some(Instant::now()));
}

pub(crate) struct NextSource {
    ui: slint::Weak<MainWindow>,
    runtime: Arc<Runtime<DesktopEnv, AppModel>>,
    navigation: NavigationController,
    selections: Arc<PlaybackSelections>,
    /// The visit to the player this is about.
    visit: Cell<u64>,
    /// Counts up with everything that ends the search.
    turn: Cell<u64>,
    tried: Cell<usize>,
    last: Cell<Option<Instant>>,
    gone: RefCell<Vec<SharedString>>,
    by_itself: Cell<bool>,
    /// Counts the sources that began to play.
    began: Cell<u64>,
}

impl NextSource {
    pub(crate) fn new(
        ui: slint::Weak<MainWindow>,
        runtime: Arc<Runtime<DesktopEnv, AppModel>>,
        navigation: NavigationController,
        selections: Arc<PlaybackSelections>,
    ) -> Rc<Self> {
        Rc::new(Self {
            ui,
            runtime,
            navigation,
            selections,
            visit: Cell::new(0),
            turn: Cell::new(0),
            tried: Cell::new(0),
            last: Cell::new(None),
            gone: RefCell::default(),
            by_itself: Cell::new(false),
            began: Cell::new(0),
        })
    }

    /// A source is about to play: whether it's the one chosen here. Yours starts all over.
    pub(crate) fn picked(&self) -> bool {
        let by_itself = self.by_itself.replace(false);
        if !by_itself {
            self.start_over();
        }
        by_itself
    }

    /// A source begins. If it takes long, the next one is opened beside it, and whichever is
    /// there first plays.
    pub(crate) fn began(self: &Rc<Self>, id: SharedString) {
        let which = self.began.get() + 1;
        self.began.set(which);
        if !crate::config::load_config().race_sources {
            return;
        }
        let this = self.clone();
        Timer::single_shot(SLOW, move || this.company(which, id));
    }

    /// Whether that source is still on and still not there.
    fn still_waits(&self, which: u64) -> Option<MainWindow> {
        let ui = self.ui.upgrade()?;
        let waits = self.began.get() == which
            && ui.get_show_player()
            && !ui.get_player_has_video_frame()
            && ui.get_player_error().is_empty();
        waits.then_some(ui)
    }

    fn company(self: &Rc<Self>, which: u64, id: SharedString) {
        let Some(ui) = self.still_waits(which) else { return };
        let Some(playing) = self.playing().filter(|playing| self.list_is_for(&ui, playing)) else {
            tracing::debug!("slow, but its list of sources isn't there");
            return;
        };
        let list = ui.get_stream_links().iter().collect::<Vec<_>>();
        // (One that has to be fetched somewhere first takes long, and you knew that.)
        let link = |id: &str| Some(self.selections.resolve(id)?.0.stream.source);
        let on = self.selections.find(&playing.stream).map_or(id, SharedString::from);
        if !list.iter().any(|source| source.id == on && ![WAITING, PEERS].contains(&source.state)) {
            tracing::debug!("slow, as was to be expected of it");
            return;
        }
        let gone: Vec<SharedString> = self.gone.borrow().iter().cloned().chain([on.clone()]).collect();
        let Some(next) = next_source(&list, &gone, |a, b| link(a) == link(b)) else { return };
        let Some(StreamSource::Url { url }) = link(&next) else { return };
        tracing::info!("the source is slow: the next one is asked as well");
        let this = slint::spawn_local({
            let this = self.clone();
            async move {
                let (tell, told) = tokio::sync::oneshot::channel();
                tokio::spawn(async move {
                    let _ = tell.send(crate::film_link::is_there(url.as_str()).await);
                });
                let there = told.await.unwrap_or(false);
                let Some(ui) = this.still_waits(which).filter(|_| there) else { return };
                tracing::info!("the next source was there first");
                this.gone.borrow_mut().push(on);
                this.by_itself.set(true);
                ui.invoke_play_stream(next);
                ui.set_player_status_message("That One Was Slow. Here’s the Next…".into());
            }
        });
        if this.is_err() {
            tracing::debug!("nobody to wait for the next source");
        }
    }

    fn start_over(&self) {
        self.turn.set(self.turn.get() + 1);
        self.tried.set(0);
        self.gone.borrow_mut().clear();
    }

    /// The one that's on didn't come, or broke off; `why`, in words.
    pub(crate) fn failed(self: &Rc<Self>, why: SharedString, too_many_requests: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_show_player() {
            return;
        }
        let visit = self.navigation.snapshot().revision;
        let last = self.last.replace(Some(Instant::now()));
        if self.visit.replace(visit) != visit || last.is_none_or(|last| last.elapsed() > PLAYED) {
            self.start_over();
        }
        self.turn.set(self.turn.get() + 1);
        self.tried.set(self.tried.get() + 1);
        let playing = self.playing();
        tracing::warn!(
            from = playing.as_ref().map(|playing| addon_of(&playing.stream)).unwrap_or_default(),
            tried = self.tried.get(),
            %why,
            "a source didn't come"
        );
        let most = if too_many_requests { TRIED_WHEN_BUSY } else { TRIED };
        let Some(playing) = playing.filter(|_| self.tried.get() < most) else {
            return self.give_up(&ui, why);
        };
        let old = LIST_CAME.get().is_none_or(|came| came.elapsed() > GOOD_FOR);
        if old || !self.list_is_for(&ui, &playing) {
            self.ask_again(&ui, &playing);
        }
        ui.set_player_error("".into());
        ui.set_player_has_video_frame(false);
        ui.set_player_buffering(false);
        ui.set_player_loading(true);
        self.look(self.turn.get(), Instant::now(), playing, why);
    }

    /// What the player has on, if add-ons have sources for it.
    fn playing(&self) -> Option<Selected> {
        let model = self.runtime.model().ok()?;
        let playing = model.player.selected.clone()?;
        (playing.stream_request.is_some() && playing.meta_request.is_some()).then_some(playing)
    }

    fn list_is_for(&self, ui: &MainWindow, playing: &Selected) -> bool {
        playing
            .stream_request
            .as_ref()
            .is_some_and(|request| ui.get_stream_links_for() == request.path.id.as_str())
            && ui.get_stream_links().row_count() > 0
    }

    fn ask_again(&self, ui: &MainWindow, playing: &Selected) {
        let (Some(request), Some(title)) = (&playing.stream_request, &playing.meta_request) else {
            return;
        };
        LIST_CAME.set(None);
        ui.set_stream_links(Default::default());
        ui.set_stream_links_for("".into());
        ui.set_player_status_message("Looking for Another Source…".into());
        // (The same request twice is no request to Core: it has to let go of it first.)
        self.runtime.dispatch(RuntimeAction {
            field: Some(AppModelField::MetaDetails),
            action: Action::Unload,
        });
        crate::models::details::load_meta_details_for_video(
            &self.runtime,
            title.path.id.clone(),
            Some(title.path.r#type.clone()),
            Some(request.path.id.clone()),
        );
    }

    fn look(self: &Rc<Self>, turn: u64, since: Instant, playing: Selected, why: SharedString) {
        let Some(ui) = self.ui.upgrade() else { return };
        // Closed, or something else was picked in the meantime.
        if self.turn.get() != turn
            || !ui.get_show_player()
            || self.navigation.snapshot().revision != self.visit.get()
        {
            return;
        }
        if !self.list_is_for(&ui, &playing) {
            if since.elapsed() > PATIENCE {
                return self.give_up(&ui, why);
            }
            let this = self.clone();
            Timer::single_shot(LOOK, move || this.look(turn, since, playing, why));
            return;
        }
        let list = ui.get_stream_links().iter().collect::<Vec<_>>();
        let link = |id: &str| Some(self.selections.resolve(id)?.0.stream.source);
        let same_link = |a: &str, b: &str| link(a) == link(b);
        let found = self.selections.find(&playing.stream);
        let fresh = match &found {
            // It's in the list just like that, and it didn't work.
            Some(id) => {
                self.gone.borrow_mut().push(id.as_str().into());
                None
            }
            None => self
                .selections
                .find_same(&playing.stream)
                .map(SharedString::from)
                .filter(|id| fits(&list, id) && !self.gone.borrow().contains(id)),
        };
        let words = match &fresh {
            Some(_) => "That Link Is Too Old. Here’s a Fresh One…",
            None => "That Source Doesn’t Work. Trying the Next One…",
        };
        let next = fresh.or_else(|| {
            let gone = self.gone.borrow();
            match found {
                Some(_) => next_source(&list, &gone, same_link),
                None => first_source(&list, &gone, same_link),
            }
        });
        let Some(next) = next else { return self.give_up(&ui, why) };
        tracing::info!(tried = self.tried.get(), "going on with another source");
        self.by_itself.set(true);
        ui.invoke_play_stream(next);
        ui.set_player_status_message(words.into());
    }

    fn give_up(&self, ui: &MainWindow, why: SharedString) {
        let tried = self.tried.get();
        self.start_over();
        ui.set_player_status_message("".into());
        ui.set_player_loading(false);
        ui.set_player_buffering(false);
        ui.set_player_has_video_frame(false);
        ui.set_player_error(match tried {
            0 | 1 => why,
            _ => format!("{tried} sources didn’t load.\n{why}").into(),
        });
    }
}

/// The add-on a source is from, as far as its own words say. For the log.
pub(crate) fn addon_of(stream: &Stream) -> String {
    crate::stream_badges::read(
        stream.name.as_deref().unwrap_or_default(),
        stream.description.as_deref().unwrap_or_default(),
        "",
        None,
    )
    .from
}

fn fits(list: &[StreamLink], id: &SharedString) -> bool {
    list.iter().any(|source| source.id == *id && !source.plain && source.state != WAITING)
}

/// The next of the list that's like the last one that's gone, and from the top after the last.
/// Never one that has to be fetched somewhere first, and none from other people's computers
/// when the one you picked wasn't.
fn next_source(
    list: &[StreamLink],
    gone: &[SharedString],
    same_link: impl Fn(&str, &str) -> bool,
) -> Option<SharedString> {
    let at = list.iter().position(|source| Some(&source.id) == gone.last())?;
    let picked = &list[at];
    list[at + 1..]
        .iter()
        .chain(&list[..at])
        .find(|source| {
            !source.filtered
                && source.plain == picked.plain
                && (source.state == READY
                    || (source.state == picked.state && source.state != WAITING))
                && !gone.iter().any(|gone| *gone == source.id || same_link(gone, &source.id))
        })
        .map(|source| source.id.clone())
}

/// The first good one, when the one that's gone isn't in the list any more.
fn first_source(
    list: &[StreamLink],
    gone: &[SharedString],
    same_link: impl Fn(&str, &str) -> bool,
) -> Option<SharedString> {
    let left = list
        .iter()
        .filter(|source| !source.filtered && !source.plain)
        .filter(|source| !gone.iter().any(|gone| *gone == source.id || same_link(gone, &source.id)))
        .collect::<Vec<_>>();
    left.iter()
        .find(|source| source.state == READY)
        .or_else(|| left.iter().find(|source| ![WAITING, PEERS].contains(&source.state)))
        .map(|source| source.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, state: i32) -> StreamLink {
        StreamLink {
            id: id.into(),
            state,
            ..Default::default()
        }
    }

    fn ids(gone: &[&str]) -> Vec<SharedString> {
        gone.iter().map(|id| SharedString::from(*id)).collect()
    }

    #[test]
    fn a_source_that_fails_is_followed_by_the_next_one_like_it() {
        let mut list = vec![
            source("a", 1),
            source("b", 2),
            source("c", 3),
            source("d", 1),
            source("e", 5),
            source("g", 1),
            source("f", 1),
        ];
        list[3].filtered = true;
        let next = |gone: &[&str]| {
            next_source(&list, &ids(gone), |a, b| (a, b) == ("a", "g")).map(|id| id.to_string())
        };
        // Not the one that has to be fetched, not from peers, not the hidden one, and not
        // the same link under another name.
        assert_eq!(next(&["a"]).as_deref(), Some("f"));
        // From the top after the last one, and none twice.
        assert_eq!(next(&["f"]).as_deref(), Some("a"));
        assert_eq!(next(&["a", "f"]), None);
        // From peers: a ready one is as good.
        assert_eq!(next(&["c"]).as_deref(), Some("g"));
        // Waiting ones never by themselves, even after another.
        assert_eq!(next(&["b"]).as_deref(), Some("g"));
        // One that isn't in the list.
        assert_eq!(next(&["trailer"]), None);
        assert_eq!(next(&[]), None);
    }

    #[test]
    fn a_message_is_no_source_to_go_on_with() {
        let mut list = vec![source("a", 0), source("note", 0), source("b", 0)];
        list[1].plain = true;
        assert_eq!(next_source(&list, &ids(&["a"]), |_, _| false).as_deref(), Some("b"));
        list[0].plain = true;
        assert_eq!(first_source(&list, &[], |_, _| false).as_deref(), Some("b"));
    }

    #[test]
    fn without_the_old_one_the_first_good_one_plays() {
        let list = vec![source("a", 2), source("b", 3), source("c", 0), source("d", 1)];
        let first = |list: &[StreamLink], gone: &[&str]| {
            first_source(list, &ids(gone), |_, _| false).map(|id| id.to_string())
        };
        assert_eq!(first(&list, &[]).as_deref(), Some("d"));
        assert_eq!(first(&list, &["d"]).as_deref(), Some("c"));
        // Nothing left but what has to be fetched, and what comes from other people.
        assert_eq!(first(&list[..2], &[]), None);
        assert!(fits(&list, &"d".into()) && !fits(&list, &"a".into()));
    }
}
