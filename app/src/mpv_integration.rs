use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow};
use playback_mpv::{
    EndReason, HdrMode, OmniphonyAudioSettings, PlaybackCommand, PlaybackController, PlaybackEvent,
    PlaybackRuntime, PlaybackState, PlayerConfig, PreviewConfig, PreviewRuntime, RenderContext,
    RenderOutcome, RenderSource, SpatialAudioMode, SubtitleStyle, ThumbnailConfig,
    ThumbnailRuntime, ThumbnailSource,
};
use slint::{
    BorrowedOpenGLTextureBuilder, BorrowedOpenGLTextureOrigin, ComponentHandle, ModelRc,
    SharedString, VecModel, winit_030::WinitWindowAccessor,
};
use stremio_core::{
    models::{
        common::Loadable,
        player::{Player, Selected, VideoParams},
    },
    runtime::{
        Runtime, RuntimeAction,
        msg::{Action, ActionLoad, ActionPlayer, ActionStreamingServer, PlayOnDeviceArgs},
    },
    types::{
        addon::ResourcePath,
        resource::{Stream, StreamSource, Subtitles},
        streaming_server::StatisticsRequest,
        streams::{AudioTrack, StreamItemState, StreamsBucket, StreamsItemKey, SubtitleTrack},
    },
};
use tokio_util::sync::CancellationToken;

use crate::{AppModel, AppModelField, MainWindow, NavigationController, NavigationIntent};
use crate::{
    EpisodeItem,
    models::{Fingerprint, SyncFingerprint},
    position,
};
use core_env::DesktopEnv;

/// How long a film from the internet has its link to itself.
const REMOTE_THUMBNAIL_DELAY: Duration = Duration::from_secs(10);
const PLAYER_DEVICE: &str = "libmpv";

/// Whether mpv runs. Without it a film would be a black page with no way out.
static READY: AtomicBool = AtomicBool::new(false);
pub(crate) const NOT_READY: &str =
    "Video can’t be played: the player didn’t start. Try installing Stremio TV again.";

pub(crate) fn now_ready() {
    READY.store(true, Ordering::Relaxed);
}

pub(crate) fn is_ready() -> bool {
    READY.load(Ordering::Relaxed)
}

type SharedPlaybackState = Arc<RwLock<Arc<PlaybackState>>>;
type SharedShaderCoordinator = Arc<Mutex<crate::shaders::ShaderCoordinator>>;

fn dispatch_shader_update(
    controller: &PlaybackController,
    ui: &slint::Weak<MainWindow>,
    update: crate::shaders::ShaderUpdate,
) {
    if let Some(command) = update.command {
        tracing::info!(
            request_id = command.request_id,
            shader_count = command.paths.len(),
            "configuring MPV video shaders"
        );
        log_command(controller.send(PlaybackCommand::ConfigureVideoShaders {
            request_id: command.request_id,
            paths: command.paths,
        }));
    }

    let projection = update.projection;
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            ui.set_player_active_shader_preset(projection.active_preset.index() as i32);
            ui.set_player_shader_preset_available(ModelRc::new(VecModel::from(
                projection.availability.to_vec(),
            )));
            ui.set_player_shader_status(SharedString::from(projection.status));
        }
    });
}

fn lock_shader_coordinator(
    coordinator: &SharedShaderCoordinator,
) -> std::sync::MutexGuard<'_, crate::shaders::ShaderCoordinator> {
    coordinator
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Default)]
struct PlaybackEventInbox {
    queue: Mutex<VecDeque<PlaybackEvent>>,
    notify: tokio::sync::Notify,
    closed: AtomicBool,
}

#[cfg(test)]
mod tests {
    use super::{
        ExternalSubtitle, PlaybackEvent, PlaybackEventInbox, PlaybackState, SessionState,
        UNKNOWN_SUBTITLE_ORIGIN, addon_origin, goes_on_at, is_final, subtitle_track_label, why_not,
    };
    use std::sync::Arc;

    fn state_at(time: f64) -> PlaybackEvent {
        PlaybackEvent::State(Arc::new(PlaybackState {
            time,
            ..PlaybackState::default()
        }))
    }

    #[tokio::test]
    async fn inbox_coalesces_adjacent_states_without_reordering_control_events() {
        let inbox = PlaybackEventInbox::default();
        inbox.push(state_at(1.0));
        inbox.push(state_at(2.0));
        inbox.push(PlaybackEvent::FileLoaded);
        inbox.push(state_at(3.0));

        match inbox.recv().await {
            Some(PlaybackEvent::State(state)) => assert_eq!(state.time, 2.0),
            event => panic!("expected latest coalesced state, got {event:?}"),
        }
        assert!(matches!(
            inbox.recv().await,
            Some(PlaybackEvent::FileLoaded)
        ));
        match inbox.recv().await {
            Some(PlaybackEvent::State(state)) => assert_eq!(state.time, 3.0),
            event => panic!("expected state after control event, got {event:?}"),
        }
    }

    #[tokio::test]
    async fn shutdown_drains_then_closes_the_inbox() {
        let inbox = PlaybackEventInbox::default();
        inbox.push(PlaybackEvent::Warning("before shutdown".to_owned()));
        inbox.push(PlaybackEvent::Shutdown);

        assert!(matches!(
            inbox.recv().await,
            Some(PlaybackEvent::Warning(_))
        ));
        assert!(matches!(inbox.recv().await, Some(PlaybackEvent::Shutdown)));
        assert!(inbox.recv().await.is_none());
    }

    fn external_subtitle(url: &str) -> ExternalSubtitle {
        ExternalSubtitle {
            url: url.to_owned(),
            title: Some(url.to_owned()),
            language: Some("eng".to_owned()),
            origin: "OpenSubtitles v3".to_owned(),
        }
    }

    fn subtitle_track(title: Option<&str>, language: Option<&str>) -> playback_mpv::SubtitleTrack {
        playback_mpv::SubtitleTrack {
            id: "1".to_owned(),
            title: title.map(ToOwned::to_owned),
            language: language.map(ToOwned::to_owned),
            codec: None,
            selected: false,
            external: true,
            source_url: None,
        }
    }

    #[test]
    fn a_link_opened_again_goes_on_where_it_was() {
        assert_eq!(goes_on_at(600, true), Some(597.0));
        assert_eq!(goes_on_at(2, true), None);
        // It never came: not from the start of the film, but where that was left.
        assert_eq!(goes_on_at(600, false), Some(600.0));
        assert_eq!(goes_on_at(0, false), None);
    }

    #[test]
    fn a_failure_is_told_in_words() {
        for error in [
            "libmpv operation failed (-13): loading failed",
            "libmpv operation failed (-17): unrecognized file format",
            "libmpv operation failed (-14): audio output initialization failed",
            "MPV command queue is full",
            "",
        ] {
            let words = why_not(error, None);
            assert!(!words.contains("mpv") && !words.contains("(-"), "{words}");
        }
        // The server's word is worth more than the player's.
        assert!(why_not("(-13)", Some(429)).contains("429"));
        assert!(why_not("(-13)", Some(502)).contains("502"));
        assert!(is_final(404) && is_final(403));
        assert!(!is_final(429) && !is_final(503) && !is_final(408));
    }

    #[test]
    fn a_url_label_falls_back_to_the_language_name() {
        assert_eq!(
            subtitle_track_label(&subtitle_track(
                Some("https://opensubtitles.example/abc.srt"),
                Some("eng"),
            )),
            "English"
        );
    }

    #[test]
    fn a_real_label_is_kept_verbatim() {
        assert_eq!(
            subtitle_track_label(&subtitle_track(Some("English (SDH)"), Some("eng"))),
            "English (SDH)"
        );
    }

    #[test]
    fn a_blank_label_falls_back_to_the_language_name() {
        assert_eq!(
            subtitle_track_label(&subtitle_track(Some("   "), Some("spa"))),
            "Spanish"
        );
    }

    #[test]
    fn an_unknown_addon_transport_gets_a_neutral_origin() {
        let addons = [(
            "https://opensubtitles.example/manifest.json".to_owned(),
            "OpenSubtitles v3".to_owned(),
        )];

        assert_eq!(
            addon_origin("https://opensubtitles.example/manifest.json", &addons),
            "OpenSubtitles v3"
        );
        assert_eq!(
            addon_origin("https://removed.example/manifest.json", &addons),
            UNKNOWN_SUBTITLE_ORIGIN
        );
    }

    #[test]
    fn subtitles_wait_for_the_media_and_are_only_added_once_per_load() {
        let mut session = SessionState::default();
        session.register_subtitles([
            external_subtitle("https://example.com/english.srt"),
            external_subtitle("https://example.com/english.srt"),
        ]);

        assert!(session.take_pending_subtitles().is_empty());
        assert_eq!(session.on_file_loaded().len(), 1);
        assert!(session.take_pending_subtitles().is_empty());
    }

    #[test]
    fn subtitles_are_added_again_after_a_same_source_recovery() {
        let mut session = SessionState::default();
        session.register_subtitles([external_subtitle("https://example.com/addon-subtitle.srt")]);

        assert_eq!(session.on_file_loaded().len(), 1);
        session.begin_subtitle_reload();
        assert!(session.take_pending_subtitles().is_empty());
        assert_eq!(session.on_file_loaded().len(), 1);
    }
}

impl PlaybackEventInbox {
    fn push(&self, event: PlaybackEvent) {
        let closes_inbox = matches!(&event, PlaybackEvent::Shutdown);
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if matches!(&event, PlaybackEvent::State(_))
            && matches!(queue.back(), Some(PlaybackEvent::State(_)))
        {
            if let Some(latest) = queue.back_mut() {
                *latest = event;
            }
        } else {
            queue.push_back(event);
        }
        drop(queue);

        if closes_inbox {
            self.closed.store(true, Ordering::Release);
            self.notify.notify_waiters();
        } else {
            self.notify.notify_one();
        }
    }

    async fn recv(&self) -> Option<PlaybackEvent> {
        loop {
            let notified = self.notify.notified();
            if let Some(event) = self
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .pop_front()
            {
                return Some(event);
            }
            if self.closed.load(Ordering::Acquire) {
                return None;
            }
            notified.await;
        }
    }
}

#[derive(Default)]
struct PlayerUiProjectionCache {
    previous: Option<Arc<PlaybackState>>,
}

#[derive(Default)]
struct UiStateScheduler {
    pending: AtomicBool,
    generation: AtomicU64,
    projection: Mutex<PlayerUiProjectionCache>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ExternalSubtitle {
    url: String,
    title: Option<String>,
    language: Option<String>,
    /// Name of the add-on that supplied this track, shown as the menu's second
    /// line the way stremio-web renders `t(track.origin)`.
    origin: String,
}

impl ExternalSubtitle {
    fn from_resource(subtitle: &Subtitles, origin: &str) -> Self {
        let url = subtitle.url.to_string();
        let title = subtitle
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| Some(url.clone()));
        let language = Some(subtitle.lang.trim())
            .filter(|language| !language.is_empty())
            .map(ToOwned::to_owned);
        Self {
            url,
            title,
            language,
            origin: origin.to_owned(),
        }
    }
}

/// URL to add-on name for every external subtitle handed to MPV. MPV only
/// reports `external-filename` back on the track, so this is the only way to
/// map a track to the add-on that supplied it.
static SUBTITLE_ORIGINS: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn subtitle_origins() -> &'static RwLock<HashMap<String, String>> {
    SUBTITLE_ORIGINS.get_or_init(Default::default)
}

fn record_subtitle_origins(subtitles: &[ExternalSubtitle]) {
    let mut origins = subtitle_origins()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for subtitle in subtitles {
        origins.insert(subtitle.url.clone(), subtitle.origin.clone());
    }
}

/// Shown for subtitles carried on the stream itself rather than fetched from an
/// add-on's subtitles resource.
const STREAM_SUBTITLE_ORIGIN: &str = "Stream";
/// Fallback when an add-on's transport URL is no longer in the profile, e.g. it
/// was uninstalled while the player was open.
const UNKNOWN_SUBTITLE_ORIGIN: &str = "Addon";

fn addon_origin(base: &str, addon_names: &[(String, String)]) -> String {
    addon_names
        .iter()
        .find(|(transport_url, _)| transport_url == base)
        .map_or_else(
            || UNKNOWN_SUBTITLE_ORIGIN.to_owned(),
            |(_, name)| name.clone(),
        )
}

fn subtitle_origin(source_url: Option<&str>) -> Option<String> {
    let source_url = source_url?;
    subtitle_origins()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(source_url)
        .cloned()
}

#[derive(Default)]
struct SessionState {
    url: Option<String>,
    /// Which episode or movie `url` was loaded for: the next one can have the same address.
    video_id: String,
    subtitle_catalog: Vec<ExternalSubtitle>,
    loaded_subtitle_urls: HashSet<String>,
    media_loaded: bool,
    last_time: u64,
    last_time_dispatch: Option<Instant>,
    last_paused: Option<bool>,
    last_video_params: Option<VideoParams>,
    load_requested_at: Option<Instant>,
    last_discord_enabled: Option<bool>,
    last_discord_activity: Option<crate::discord::Watching>,
    last_discord_projection_at: Option<Instant>,
    last_discord_paused: Option<bool>,
    // OS media-session throttle: metadata is keyed on (generation, duration, title, image) so
    // it refreshes on an episode switch, duration update, or when metadata/poster arrives.
    last_media_meta_key: Option<(u64, i64, String, Option<String>)>,
    last_media_playing: Option<bool>,
    last_media_push_at: Option<Instant>,
    tidb_segments: Vec<crate::theintrodb::TidbSegment>,
    tidb_fetched_id: Option<String>,
    tidb_task: Option<tokio::task::JoinHandle<()>>,
    playback_generation: u64,
    last_skip_button_state: Option<SkipButtonState>,
    video_hash_resolved: bool,
    cached_video_hash: Option<String>,
    /// What the player was last told is on: for which visit, the title, the heading and its line.
    last_titles: Option<(u64, Option<String>, Option<(String, String)>)>,
    episode_selector_meta_id: Option<String>,
    episode_selector_video_id: Option<String>,
    episode_selector_season: Option<i32>,
    episode_selector_fingerprint: Option<SyncFingerprint>,
    recovery: crate::player_features::RecoveryState,
    recovery_task: Option<tokio::task::JoinHandle<()>>,
    sleep_timer: Option<crate::player_features::SleepTimerState>,
    sleep_task: Option<tokio::task::JoinHandle<()>>,
    preserve_end_timer_for_next_load: bool,
    last_capture_path: Option<PathBuf>,
    stream_switch_position: Option<f64>,
    /// The link that MPV has for it (`film_link`).
    opened: Option<String>,
    /// Where the source that's on was to start.
    start_at: Option<f64>,
    /// It's no film at all, but an add-on's few words about it.
    a_message: bool,
    pending_pause_restore: Option<bool>,
    /// Whether anything of this source was seen, since it was chosen.
    came: bool,
    /// Nobody picked it: it's the next one, because the one before it didn't come.
    by_itself: bool,
    /// The source that was chosen last, and whether by itself, until the core has it. Then
    /// it's opened, even when its link is the one that's open already.
    chosen: Option<(Stream, bool)>,
}

impl SessionState {
    fn begin_subtitle_source(&mut self) {
        self.subtitle_catalog.clear();
        self.begin_subtitle_reload();
    }

    fn begin_subtitle_reload(&mut self) {
        self.loaded_subtitle_urls.clear();
        self.media_loaded = false;
        subtitle_origins()
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    fn register_subtitles(&mut self, subtitles: impl IntoIterator<Item = ExternalSubtitle>) {
        for subtitle in subtitles {
            if !self
                .subtitle_catalog
                .iter()
                .any(|known| known.url == subtitle.url)
            {
                self.subtitle_catalog.push(subtitle);
            }
        }
    }

    fn on_file_loaded(&mut self) -> Vec<ExternalSubtitle> {
        self.media_loaded = true;
        self.take_pending_subtitles()
    }

    fn take_pending_subtitles(&mut self) -> Vec<ExternalSubtitle> {
        if !self.media_loaded {
            return Vec::new();
        }
        let mut pending = Vec::new();
        for subtitle in &self.subtitle_catalog {
            if self.loaded_subtitle_urls.insert(subtitle.url.clone()) {
                pending.push(subtitle.clone());
            }
        }
        pending
    }
}

/// Core requests subtitles from every installed add-on that offers the resource
/// (`AggrRequest::AllOfResource`), so `player.subtitles` holds one entry per
/// add-on. Take them all, tagging each with the add-on's name for the menu.
fn collect_player_subtitles(
    player: &Player,
    addon_names: &[(String, String)],
) -> Vec<ExternalSubtitle> {
    let mut subtitles = Vec::new();
    if let Some(selected) = player.selected.as_ref() {
        subtitles.extend(
            selected
                .stream
                .subtitles
                .iter()
                .map(|subtitle| ExternalSubtitle::from_resource(subtitle, STREAM_SUBTITLE_ORIGIN)),
        );
    }
    for resource in &player.subtitles {
        let Some(Loadable::Ready(addon_subtitles)) = resource.content.as_ref() else {
            continue;
        };
        let origin = addon_origin(resource.request.base.as_str(), addon_names);
        subtitles.extend(
            addon_subtitles
                .iter()
                .map(|subtitle| ExternalSubtitle::from_resource(subtitle, &origin)),
        );
    }
    subtitles
}

fn send_external_subtitles(
    controller: &PlaybackController,
    subtitles: Vec<ExternalSubtitle>,
    ui: &slint::Weak<MainWindow>,
) {
    // Recorded here rather than at the call sites: subtitles reach MPV both
    // from `sync_player` and from the file-loaded handler, and only tracks whose
    // origin was registered can show their add-on name in the menu.
    record_subtitle_origins(&subtitles);
    for subtitle in subtitles {
        send_or_show(
            controller,
            PlaybackCommand::AddSubtitle {
                url: subtitle.url,
                title: subtitle.title,
                language: subtitle.language,
            },
            ui,
        );
    }
}

#[derive(Clone)]
struct PlayerEpisodeProjection {
    id: String,
    title: String,
    released: String,
    thumbnail_url: String,
    season: i32,
    episode_num: i32,
    is_upcoming: bool,
    is_watched: bool,
    is_scheduled: bool,
    progress: f32,
    can_play: bool,
}

struct PlayerEpisodeSelectorProjection {
    fingerprint: SyncFingerprint,
    meta_id: String,
    seasons: Vec<i32>,
    active_season: i32,
    active_episode_idx: i32,
    active_video_id: String,
    has_next_episode: bool,
    next_episode_title: String,
    next_episode_thumbnail_url: String,
    series_name: String,
    series_runtime: String,
    series_release_year: String,
    series_description: String,
    series_logo_url: String,
    active_season_watched: bool,
    episodes: Vec<PlayerEpisodeProjection>,
}

#[cfg_attr(feature = "profiling", hotpath::measure)]
pub(crate) fn format_player_title(
    player: &Player,
    library: Option<&stremio_core::types::library::LibraryBucket>,
) -> Option<String> {
    let selected = player.selected.as_ref()?;
    let stream_request = selected.stream_request.as_ref()?;
    let video_id = &stream_request.path.id;

    if let Some(Loadable::Ready(meta_item)) =
        player.meta_item.as_ref().and_then(|m| m.content.as_ref())
    {
        let meta_name = &crate::live_guide::plain_name(&meta_item.preview.r#type, &meta_item.preview.name).into_owned();
        if meta_item.preview.behavior_hints.default_video_id.is_some() {
            return Some(meta_name.clone());
        }
        if let Some(video) = meta_item.videos.iter().find(|v| v.id == *video_id) {
            if let Some(series_info) = &video.series_info {
                if !video.title.is_empty() && video.title != *meta_name {
                    return Some(format!(
                        "{} - {} ({}x{})",
                        meta_name, video.title, series_info.season, series_info.episode
                    ));
                } else {
                    return Some(format!(
                        "{} ({}x{})",
                        meta_name, series_info.season, series_info.episode
                    ));
                }
            } else if !video.title.is_empty() && video.title != *meta_name {
                return Some(format!("{} - {}", meta_name, video.title));
            } else {
                return Some(meta_name.clone());
            }
        }
        return Some(meta_name.clone());
    }

    if let Some(library) = library {
        let meta_id = stream_request
            .path
            .id
            .split(':')
            .next()
            .unwrap_or(&stream_request.path.id);
        if let Some(lib_item) = library
            .items
            .get(&stream_request.path.id)
            .or_else(|| library.items.get(meta_id))
        {
            return Some(crate::live_guide::plain_name(&lib_item.r#type, &lib_item.name).into_owned());
        }
    }

    None
}

/// "S1, E3 · Fog", as far as it is known.
pub(crate) fn episode_line(season: u32, episode: u32, title: &str) -> String {
    let mut line = match (season, episode) {
        (_, 0) => String::new(),
        (0, episode) => format!("Special {episode}"),
        (season, episode) => format!("S{season}, E{episode}"),
    };
    if !title.is_empty() {
        if !line.is_empty() {
            line.push_str(" · ");
        }
        line.push_str(title);
    }
    line
}

/// What the player says is on: the show or the movie, and which episode of it.
fn heading_and_line(player: &Player) -> Option<(String, String)> {
    let video_id = selected_player_video_id(player);
    let Loadable::Ready(meta_item) = player.meta_item.as_ref()?.content.as_ref()? else {
        return None;
    };
    let name = &meta_item.preview.name;
    let line = meta_item
        .videos
        .iter()
        .find(|video| video.id == video_id)
        .filter(|_| meta_item.preview.behavior_hints.default_video_id.is_none())
        .map(|video| {
            let (season, episode) = video
                .series_info
                .as_ref()
                .map(|info| (info.season, info.episode))
                .unwrap_or_default();
            let title = if video.title == *name { "" } else { video.title.as_str() };
            episode_line(season, episode, title)
        })
        .unwrap_or_default();
    Some((crate::live_guide::plain_name(&meta_item.preview.r#type, name).into_owned(), line))
}

/// For the pause screen: what this episode or film is about, and its year, length and kind.
fn about_and_facts(player: &Player) -> (String, String) {
    let Some(meta) = player.meta_item.as_ref().and_then(|meta| meta.content.as_ref()).and_then(Loadable::ready) else {
        return Default::default();
    };
    let id = selected_player_video_id(player);
    let video = meta.videos.iter().find(|video| video.id == id && video.series_info.is_some());
    let about = video
        .and_then(|video| video.overview.clone())
        .filter(|text| !text.trim().is_empty())
        .or_else(|| meta.preview.description.clone())
        .unwrap_or_default();
    let year = match video {
        Some(video) => video.released.map(|day| day.format("%Y").to_string()),
        None => meta.preview.release_info.clone(),
    };
    let kinds = meta.preview.links.iter().filter(|link| link.category.eq_ignore_ascii_case("genres")).map(|link| link.name.clone()).take(2);
    let facts = year.into_iter().chain(meta.preview.runtime.as_deref().map(crate::how_long::short)).chain(kinds).filter(|fact| !fact.is_empty()).collect::<Vec<_>>();
    (about, facts.join("  ·  "))
}

fn selected_player_video_id(player: &Player) -> String {
    player
        .selected
        .as_ref()
        .and_then(|selected| selected.stream_request.as_ref())
        .map(|request| request.path.id.clone())
        .unwrap_or_default()
}

fn player_episode_selector_projection(
    player: &Player,
    streams: &StreamsBucket,
    requested_season: Option<i32>,
) -> Option<PlayerEpisodeSelectorProjection> {
    let meta_item = player
        .meta_item
        .as_ref()?
        .content
        .as_ref()
        .and_then(Loadable::ready)?;
    let seasons = crate::models::details::ordered_series_seasons(meta_item);
    if seasons.is_empty() {
        return None;
    }

    let active_video_id = selected_player_video_id(player);
    let selected_season = player
        .series_info
        .as_ref()
        .map(|info| info.season as i32)
        .or_else(|| {
            meta_item
                .videos
                .iter()
                .find(|video| video.id == active_video_id)
                .and_then(|video| video.series_info.as_ref())
                .map(|info| info.season as i32)
        });
    let active_season = requested_season
        .filter(|season| seasons.contains(season))
        .or_else(|| selected_season.filter(|season| seasons.contains(season)))
        .unwrap_or(seasons[0]);
    let videos = crate::models::details::series_videos(meta_item, active_season);
    let is_scheduled = meta_item.preview.behavior_hints.has_scheduled_videos;
    let now = chrono::Utc::now();
    let mut fingerprint = Fingerprint::new();
    fingerprint.str(&meta_item.preview.id);
    fingerprint.usize(seasons.len());
    for season in &seasons {
        fingerprint.u64(*season as u64);
    }
    fingerprint.u64(active_season as u64);
    fingerprint.str(&active_video_id);
    fingerprint.bool(player.next_video.is_some());
    let next_episode_title = player
        .next_video
        .as_ref()
        .map(|video| {
            let base_title = if video.title.is_empty() {
                format!(
                    "Episode {}",
                    video.series_info.as_ref().map(|i| i.episode).unwrap_or(1)
                )
            } else {
                video.title.clone()
            };
            if let Some(info) = &video.series_info {
                format!("{base_title} (S{}E{})", info.season, info.episode)
            } else {
                base_title
            }
        })
        .unwrap_or_default();
    let next_episode_thumbnail_url = player
        .next_video
        .as_ref()
        .and_then(|video| video.thumbnail.clone())
        .or_else(|| meta_item.preview.poster.as_ref().map(ToString::to_string))
        .unwrap_or_default();
    let series_name = crate::live_guide::plain_name(&meta_item.preview.r#type, &meta_item.preview.name).into_owned();
    let series_runtime = meta_item.preview.runtime.clone().unwrap_or_default();
    let series_release_year = meta_item
        .preview
        .released
        .map(|released| released.format("%Y").to_string())
        .unwrap_or_default();
    let series_description = meta_item.preview.description.clone().unwrap_or_default();
    let series_logo_url = meta_item
        .preview
        .logo
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    fingerprint.str(&next_episode_title);
    fingerprint.str(&next_episode_thumbnail_url);
    fingerprint.str(&series_name);
    fingerprint.str(&series_runtime);
    fingerprint.str(&series_release_year);
    fingerprint.str(&series_description);
    fingerprint.str(&series_logo_url);

    let episodes = videos
        .into_iter()
        .map(|video| {
            let episode_num = video
                .series_info
                .as_ref()
                .map(|info| info.episode as i32)
                .unwrap_or_default();
            let released = video
                .released
                .map(|date| date.format("%b %-d, %Y").to_string())
                .unwrap_or_default();
            let thumbnail_url = video
                .thumbnail
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            let is_upcoming = is_scheduled
                && video
                    .released
                    .map(|released| released > now)
                    .unwrap_or(false);
            let is_watched = player
                .watched
                .as_ref()
                .map(|watched| watched.get_video(&video.id))
                .unwrap_or_default();
            let progress = player
                .library_item
                .as_ref()
                .filter(|item| item.state.video_id.as_deref() == Some(video.id.as_str()))
                .map(|item| item.progress() as f32)
                .unwrap_or_default();
            let can_play = streams.items.contains_key(&StreamsItemKey {
                meta_id: meta_item.preview.id.clone(),
                video_id: video.id.clone(),
            });

            fingerprint.str(&video.id);
            fingerprint.str(&video.title);
            fingerprint.str(&released);
            fingerprint.str(&thumbnail_url);
            fingerprint.u64(episode_num as u64);
            fingerprint.bool(is_upcoming);
            fingerprint.bool(is_watched);
            fingerprint.bool(is_scheduled);
            fingerprint.bool(can_play);

            PlayerEpisodeProjection {
                id: video.id.clone(),
                title: video.title.clone(),
                released,
                thumbnail_url,
                season: active_season,
                episode_num,
                is_upcoming,
                is_watched,
                is_scheduled,
                progress,
                can_play,
            }
        })
        .collect::<Vec<_>>();
    let active_episode_idx = episodes
        .iter()
        .position(|episode| episode.id == active_video_id)
        .unwrap_or_default() as i32;
    let active_season_watched =
        !episodes.is_empty() && episodes.iter().all(|episode| episode.is_watched);

    Some(PlayerEpisodeSelectorProjection {
        fingerprint: fingerprint.finish(),
        meta_id: meta_item.preview.id.clone(),
        seasons,
        active_season,
        active_episode_idx,
        active_video_id,
        has_next_episode: player.next_video.is_some(),
        next_episode_title,
        next_episode_thumbnail_url,
        series_name,
        series_runtime,
        series_release_year,
        series_description,
        series_logo_url,
        active_season_watched,
        episodes,
    })
}

fn apply_player_episode_selector(
    ui: &MainWindow,
    ui_weak: &slint::Weak<MainWindow>,
    projection: PlayerEpisodeSelectorProjection,
) {
    let hide_spoilers = ui.get_settings_hide_spoilers();
    let next_episode_url = url::Url::parse(&projection.next_episode_thumbnail_url).ok();
    let (next_episode_poster, next_episode_url) = match &next_episode_url {
        Some(url) if hide_spoilers => {
            let url = crate::image_cache::veiled(url.as_str());
            (crate::image_cache::wanted(crate::image_cache::Size::Card, &url), url)
        }
        url => (
            crate::image_cache::get_poster_image(url, ui_weak),
            projection.next_episode_thumbnail_url,
        ),
    };
    let series_logo_url = url::Url::parse(&projection.series_logo_url).ok();
    let series_logo = crate::image_cache::get_poster_image(&series_logo_url, ui_weak);
    let episodes = projection
        .episodes
        .into_iter()
        .map(|episode| {
            let hidden = hide_spoilers
                && !episode.is_watched
                && episode.id != projection.active_video_id;
            let thumbnail_url = url::Url::parse(&episode.thumbnail_url)
                .map(|url| match hidden {
                    true => crate::image_cache::veiled(url.as_str()),
                    false => url.into(),
                })
                .unwrap_or_default();
            EpisodeItem {
                mark: crate::filler::mark(&projection.meta_id, &episode.id).into(),
                saved: crate::offline::is_saved(&episode.id),
                id: episode.id.into(),
                title: episode.title.into(),
                released: episode.released.into(),
                thumbnail: crate::image_cache::kept(
                    crate::image_cache::Size::Card,
                    &thumbnail_url,
                ),
                thumbnail_url: thumbnail_url.into(),
                season: episode.season,
                episode_num: episode.episode_num,
                is_upcoming: episode.is_upcoming,
                is_watched: episode.is_watched,
                is_scheduled: episode.is_scheduled,
                progress: episode.progress,
                can_play: episode.can_play,
            }
        })
        .collect::<Vec<_>>();

    ui.set_player_is_series(true);
    ui.set_player_seasons(ModelRc::new(VecModel::from(projection.seasons)));
    ui.set_player_active_season(projection.active_season);
    ui.set_player_episodes(ModelRc::new(VecModel::from(episodes)));
    ui.set_player_active_episode_idx(projection.active_episode_idx);
    ui.set_player_active_video_id(projection.active_video_id.into());
    ui.set_player_has_next_episode(projection.has_next_episode);
    ui.set_player_next_episode_title(projection.next_episode_title.into());
    ui.set_player_next_episode_poster(next_episode_poster);
    ui.set_player_next_episode_poster_url(next_episode_url.into());
    ui.set_player_series_name(projection.series_name.as_str().into());
    ui.set_player_next_series_name(projection.series_name.into());
    ui.set_player_series_runtime(projection.series_runtime.into());
    ui.set_player_series_release_year(projection.series_release_year.into());
    ui.set_player_series_description(projection.series_description.into());
    ui.set_player_series_logo_url(projection.series_logo_url.into());
    ui.set_player_series_logo(series_logo);
    ui.set_player_active_season_watched(projection.active_season_watched);
}

fn clear_player_episode_selector(ui: &MainWindow) {
    ui.set_player_is_series(false);
    ui.set_player_seasons(ModelRc::new(VecModel::from(Vec::<i32>::new())));
    ui.set_player_episodes(ModelRc::new(VecModel::from(Vec::<EpisodeItem>::new())));
    ui.set_player_active_video_id("".into());
    ui.set_player_active_episode_idx(0);
    ui.set_player_has_next_episode(false);
    ui.set_player_next_episode_title("".into());
    ui.set_player_next_episode_poster(slint::Image::default());
    ui.set_player_next_episode_poster_url("".into());
    ui.set_player_series_name("".into());
    ui.set_player_next_series_name("".into());
    ui.set_player_series_runtime("".into());
    ui.set_player_series_release_year("".into());
    ui.set_player_series_description("".into());
    ui.set_player_series_logo_url("".into());
    ui.set_player_series_logo(slint::Image::default());
    ui.set_player_active_season_watched(false);
    ui.set_player_show_playlist_drawer(false);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SkipButtonState {
    Hidden,
    Intro,
    Recap,
    Credits,
    Outro,
    Preview,
}

impl SkipButtonState {
    fn label(self) -> &'static str {
        match self {
            Self::Hidden => "",
            Self::Intro => "Skip Intro",
            Self::Recap => "Skip Recap",
            Self::Credits => "Skip Credits",
            Self::Outro => "Skip Outro",
            Self::Preview => "Skip Preview",
        }
    }

    fn is_visible(self) -> bool {
        self != Self::Hidden
    }
}

fn embedded_chapter_skip(state: &PlaybackState) -> Option<(SkipButtonState, f64)> {
    state
        .chapters
        .iter()
        .find(|chapter| state.time >= chapter.start && state.time < chapter.end)
        .and_then(|chapter| {
            let title = chapter.title.to_ascii_lowercase();
            let kind = crate::config::with_config(|config| {
                if config.tidb_show_recap
                    && (title.contains("recap") || title.contains("previously"))
                {
                    SkipButtonState::Recap
                } else if config.tidb_show_intro
                    && (title.contains("intro") || title.contains("opening"))
                {
                    SkipButtonState::Intro
                } else if config.tidb_show_credits && title.contains("outro") {
                    SkipButtonState::Outro
                } else if config.tidb_show_credits
                    && (title.contains("credit") || title.contains("ending"))
                {
                    SkipButtonState::Credits
                } else if config.tidb_show_preview && title.contains("preview") {
                    SkipButtonState::Preview
                } else {
                    SkipButtonState::Hidden
                }
            });
            kind.is_visible().then_some((kind, chapter.end))
        })
}

struct StatisticsPoll {
    key: (String, u16),
    cancellation: CancellationToken,
}

#[derive(Clone)]
pub struct NativePlaybackBridge {
    controller: PlaybackController,
    omniphony_decoder_available: bool,
    core: Arc<Runtime<DesktopEnv, AppModel>>,
    state: SharedPlaybackState,
    session: Arc<Mutex<SessionState>>,
    statistics_poll: Arc<Mutex<Option<StatisticsPoll>>>,
    discord_rpc: Arc<crate::discord::DiscordRpc>,
    media_session: Arc<crate::media_session::MediaSession>,
    autohide_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: tokio::runtime::Handle,
    shaders: SharedShaderCoordinator,
    thumbnails: crate::thumbnail_preview::ThumbnailPreview,
    previews: crate::preview_player::PreviewPlayer,
    capture_directory: Arc<PathBuf>,
    capture_sequence: Arc<AtomicU64>,
}

pub struct NativePlayback {
    runtime: PlaybackRuntime,
    thumbnail_runtime: Option<ThumbnailRuntime>,
    preview_runtime: Option<PreviewRuntime>,
    bridge: NativePlaybackBridge,
    event_task: tokio::task::JoinHandle<()>,
}

pub(crate) struct PreparedPlaybackFiles {
    config_dir: PathBuf,
    capture_directory: PathBuf,
    shader_readiness: [bool; crate::shaders::SHADER_PRESET_COUNT],
}

pub(crate) async fn prepare_playback_files() -> anyhow::Result<PreparedPlaybackFiles> {
    tokio::task::spawn_blocking(|| {
        let config_dir = resolve_config_dir();
        std::fs::create_dir_all(&config_dir).with_context(|| {
            format!(
                "could not create MPV config directory {}",
                config_dir.display()
            )
        })?;
        if let Err(error) = crate::shaders::ensure_anime4k_shaders(&config_dir) {
            tracing::warn!(%error, "could not prepare the bundled video shaders");
        }
        if let Err(error) = crate::thumbnail_preview::disable_legacy_script(&config_dir) {
            tracing::warn!(%error, "could not disable the obsolete generated ThumbFast script");
        }
        let shader_readiness = crate::shaders::preset_readiness(&config_dir.join("shaders"));
        let capture_directory = crate::player_features::prepare_capture_directory()
            .context("could not prepare the frame capture directory")?;
        Ok(PreparedPlaybackFiles {
            config_dir,
            capture_directory,
            shader_readiness,
        })
    })
    .await
    .context("MPV file preparation task stopped")?
}

impl NativePlayback {
    #[expect(
        clippy::too_many_arguments,
        reason = "startup wiring passes each independent collaborator (UI, core, navigation, presence integrations, runtime) once; a bundle struct would only be built and destructured at this single call site"
    )]
    pub fn start(
        ui: &MainWindow,
        core: &Arc<Runtime<DesktopEnv, AppModel>>,
        hardware_decoding: bool,
        navigation: NavigationController,
        discord_rpc: Arc<crate::discord::DiscordRpc>,
        media_session: Arc<crate::media_session::MediaSession>,
        runtime_handle: tokio::runtime::Handle,
        prepared_files: PreparedPlaybackFiles,
    ) -> anyhow::Result<Self> {
        let state = Arc::new(RwLock::new(Arc::new(PlaybackState::default())));
        let session = Arc::new(Mutex::new(SessionState::default()));
        let statistics_poll = Arc::new(Mutex::new(None));
        let controller_slot = Arc::new(OnceLock::<PlaybackController>::new());
        let ui_state_scheduler = Arc::new(UiStateScheduler::default());
        let autohide_task = Arc::new(Mutex::new(None));

        let PreparedPlaybackFiles {
            config_dir,
            capture_directory,
            shader_readiness,
        } = prepared_files;
        tracing::info!(
            hardware_decoding,
            config_dir = %config_dir.display(),
            "initializing native MPV playback"
        );
        let app_config = crate::config::load_config();
        let thumbnails = crate::thumbnail_preview::ThumbnailPreview::new(
            app_config.thumbnail_previews_enabled,
            ui.as_weak(),
        );
        let thumbnail_events = thumbnails.clone();
        let thumbnail_runtime = match ThumbnailRuntime::start(
            ThumbnailConfig {
                hardware_decoding,
                fetch: Some(crate::film_parts::fetch(runtime_handle.clone())),
                ..ThumbnailConfig::default()
            },
            move |event| {
                thumbnail_events.handle_event(event);
            },
        ) {
            Ok(runtime) => {
                thumbnails.attach_controller(runtime.controller());
                Some(runtime)
            }
            Err(error) => {
                tracing::warn!(%error, "timeline thumbnail decoder could not be initialized");
                thumbnails.worker_failed(error.to_string());
                None
            }
        };
        let previews = crate::preview_player::PreviewPlayer::new(
            app_config.hover_trailer_previews_enabled,
            ui.as_weak(),
        );
        let preview_events = previews.clone();
        let preview_runtime = match PreviewRuntime::start(
            PreviewConfig {
                hardware_decoding,
                ytdl_path: resolve_ytdl_path(),
                ..PreviewConfig::default()
            },
            move |event| {
                preview_events.handle_event(event);
            },
        ) {
            Ok(runtime) => {
                previews.attach_controller(runtime.controller());
                Some(runtime)
            }
            Err(error) => {
                tracing::warn!(%error, "hover trailer preview decoder could not be initialized");
                previews.worker_failed(error.to_string());
                None
            }
        };
        let desired_shader_preset =
            crate::shaders::preset_from_config(app_config.active_shader_preset);
        let shader_coordinator = Arc::new(Mutex::new(
            crate::shaders::ShaderCoordinator::with_readiness(
                desired_shader_preset,
                shader_readiness,
            ),
        ));
        tracing::info!(
            desired_preset = ?desired_shader_preset,
            shaders_enabled = app_config.shaders_enabled,
            "loaded video shader preference"
        );
        let download_config_dir = config_dir.clone();
        let spatial_audio_sofa_path = resolve_spatial_audio_sofa_path(&config_dir);
        let omniphony_config_path = config_dir.join("omniphony").join("config.yaml");
        let event_inbox = Arc::new(PlaybackEventInbox::default());
        let runtime_event_inbox = event_inbox.clone();
        let runtime = PlaybackRuntime::start(
            PlayerConfig {
                config_dir: Some(config_dir),
                hardware_decoding,
                volume: f64::from(crate::config::load_config().volume),
                spatial_audio_sofa_path,
                omniphony_config_path: Some(omniphony_config_path),
                ytdl_path: resolve_ytdl_path(),
            },
            move |event| {
                runtime_event_inbox.push(event);
            },
        )
        .context("could not initialize the MPV playback engine")?;
        let omniphony_decoder_available = runtime.omniphony_decoder_available();
        let controller = runtime.controller();
        controller_slot
            .set(controller.clone())
            .map_err(|_| anyhow!("MPV controller was initialized twice"))?;
        if let Ok(model) = core.model() {
            let settings = &model.ctx.profile.settings;
            log_command(controller.send(PlaybackCommand::SetSubtitleScale(
                f64::from(settings.subtitles_size) / 100.0,
            )));
            ui.set_player_seek_step_seconds(settings.seek_time_duration as f32 / 1_000.0);
            ui.set_player_short_seek_step_seconds(
                settings.seek_short_time_duration as f32 / 1_000.0,
            );
            ui.set_player_subtitle_size_percent(f32::from(settings.subtitles_size));
            ui.set_player_subtitle_offset_percent(f32::from(settings.subtitles_offset));
            place_subtitles(ui, &controller);
        }
        let shader_ui = ui.as_weak();
        let initial_shader_update = {
            let mut coordinator = lock_shader_coordinator(&shader_coordinator);
            coordinator.initial_update()
        };
        dispatch_shader_update(&controller, &shader_ui, initial_shader_update);

        if !crate::shaders::anime4k_presets_ready(&shader_readiness) {
            let download_started = {
                let mut coordinator = lock_shader_coordinator(&shader_coordinator);
                coordinator.set_download_state(true, None)
            };
            dispatch_shader_update(&controller, &shader_ui, download_started);

            let download_controller = controller.clone();
            let download_coordinator = shader_coordinator.clone();
            let download_ui = shader_ui.clone();
            runtime_handle.spawn(async move {
                let error = crate::shaders::download_shaders_if_needed(&download_config_dir)
                    .await
                    .err()
                    .map(|error| error.to_string());
                let update = {
                    let mut coordinator = lock_shader_coordinator(&download_coordinator);
                    coordinator
                        .complete_download(&download_config_dir.join("shaders"), error.clone())
                };
                if let Some(error) = error {
                    tracing::warn!(%error, "Anime4K shader download failed");
                }
                dispatch_shader_update(&download_controller, &download_ui, update);
            });
        }
        install_renderer(
            ui,
            runtime.render_source(),
            state.clone(),
            session.clone(),
            controller.clone(),
            shader_coordinator.clone(),
        )?;

        let event_state = state.clone();
        let event_session = session.clone();
        let event_core = core.clone();
        let event_ui = ui.as_weak();
        let event_controller = controller_slot.clone();
        let event_scheduler = ui_state_scheduler.clone();
        let event_discord_rpc = discord_rpc.clone();
        let event_media_session = media_session.clone();
        let event_autohide_task = autohide_task.clone();
        let event_runtime_handle = runtime_handle.clone();
        let event_shader_coordinator = shader_coordinator.clone();
        let event_thumbnails = thumbnails.clone();
        runtime_handle.spawn(crate::film_link::listen());
        let event_task = runtime_handle.spawn(async move {
            while let Some(event) = event_inbox.recv().await {
                handle_event(
                    event,
                    &event_state,
                    &event_session,
                    &event_core,
                    &event_controller,
                    &event_ui,
                    &event_scheduler,
                    &event_discord_rpc,
                    &event_media_session,
                    &event_autohide_task,
                    &event_runtime_handle,
                    &event_shader_coordinator,
                    &event_thumbnails,
                );
            }
            tracing::debug!("MPV application event pump stopped");
        });
        tracing::info!("native MPV playback initialized");

        let bridge = NativePlaybackBridge {
            controller,
            omniphony_decoder_available,
            core: core.clone(),
            state,
            session,
            statistics_poll,
            discord_rpc,
            media_session,
            autohide_task: autohide_task.clone(),
            runtime_handle,
            shaders: shader_coordinator,
            thumbnails,
            previews,
            capture_directory: Arc::new(capture_directory),
            capture_sequence: Arc::new(AtomicU64::new(1)),
        };
        bridge.install_callbacks(ui, core, navigation);
        Ok(Self {
            runtime,
            thumbnail_runtime,
            preview_runtime,
            bridge,
            event_task,
        })
    }

    pub fn bridge(&self) -> NativePlaybackBridge {
        self.bridge.clone()
    }

    pub fn shutdown(self) -> anyhow::Result<()> {
        self.bridge.cancel_statistics_poll();
        self.bridge.cancel_background_tasks();
        let _ = self.bridge.discord_rpc.disconnect();
        let thumbnail_result = self
            .thumbnail_runtime
            .map(ThumbnailRuntime::shutdown)
            .transpose();
        let preview_result = self
            .preview_runtime
            .map(PreviewRuntime::shutdown)
            .transpose();
        let result = self.runtime.shutdown().map_err(Into::into);
        self.event_task.abort();
        thumbnail_result.context("thumbnail worker did not shut down cleanly")?;
        preview_result.context("hover preview worker did not shut down cleanly")?;
        result
    }
}

impl NativePlaybackBridge {
    pub fn omniphony_decoder_available(&self) -> bool {
        self.omniphony_decoder_available
    }

    /// Handle onto the hover trailer preview engine for UI callback wiring.
    pub fn previews(&self) -> crate::preview_player::PreviewPlayer {
        self.previews.clone()
    }

    pub fn set_spatial_audio_mode(&self, mode: SpatialAudioMode) {
        log_command(
            self.controller
                .send(PlaybackCommand::SetSpatialAudioMode(mode)),
        );
    }

    pub fn configure_omniphony_audio(&self, settings: OmniphonyAudioSettings) {
        log_command(
            self.controller
                .send(PlaybackCommand::ConfigureOmniphonyAudio(settings)),
        );
    }

    pub fn recenter_omniphony_head(&self) {
        log_command(self.controller.send(PlaybackCommand::RecenterOmniphonyHead));
    }

    pub fn stop_for_profile_switch(&self) {
        self.cancel_statistics_poll();
        self.cancel_background_tasks();
        {
            let mut session = lock_session(&self.session);
            cancel_sleep_timer(&mut session);
            *session = SessionState::default();
        }
        log_command(self.controller.send(PlaybackCommand::Stop));
        self.thumbnails.leave();
    }

    pub fn current_source(&self) -> Option<String> {
        lock_session(&self.session).url.clone()
    }

    pub fn current_external_subtitle(&self) -> Option<String> {
        lock_session(&self.session)
            .loaded_subtitle_urls
            .iter()
            .next()
            .cloned()
    }

    pub fn play_local_file(
        &self,
        ui: &MainWindow,
        navigation: &NavigationController,
        path: &std::path::Path,
        title: &str,
    ) {
        let Some(url) = path.to_str().map(ToOwned::to_owned) else {
            ui.set_notice("The local media path is not valid Unicode.".into());
            return;
        };
        if !path.is_file() {
            ui.set_notice("The downloaded media file is no longer available.".into());
            return;
        }
        {
            let mut session = lock_session(&self.session);
            if let Some(task) = session.recovery_task.take() {
                task.abort();
            }
            if let Some(task) = session.tidb_task.take() {
                task.abort();
            }
            cancel_sleep_timer(&mut session);
            session.playback_generation = session.playback_generation.wrapping_add(1);
            session.url = Some(url.clone());
            session.video_id.clear();
            session.begin_subtitle_source();
            session.came = false;
            session.by_itself = false;
            session.chosen = None;
            session.last_time = 0;
            session.start_at = None;
            session.a_message = false;
            session.opened = Some(url.clone());
            crate::subtitle_sync::restart();
            session.last_paused = None;
            session.load_requested_at = Some(Instant::now());
            session.recovery.reset_for_source();
            session.episode_selector_meta_id = None;
            session.episode_selector_video_id = None;
            session.episode_selector_fingerprint = None;
        }
        navigation.dispatch_and_project(ui, NavigationIntent::OpenPlayer);
        ui.set_player_title(title.into());
        ui.set_player_heading(title.into());
        ui.set_player_line("".into());
        crate::models::live::playing(ui, None);
        ui.set_player_of_title(false);
        ui.set_player_poster_image(slint::Image::default());
        ui.set_player_stream_name("Local media".into());
        ui.set_player_source_id("".into());
        ui.set_player_is_series(false);
        ui.set_player_loading(true);
        ui.set_player_error("".into());
        ui.set_player_video_frame(slint::Image::default());
        ui.set_player_has_video_frame(false);
        ui.set_player_ab_loop_a(-1.0);
        ui.set_player_ab_loop_b(-1.0);
        log_command(
            self.controller
                .send(PlaybackCommand::SetAbLoop { a: None, b: None }),
        );
        log_command(self.controller.send(PlaybackCommand::Load {
            url,
            start_at: None,
        }));
    }

    #[cfg_attr(feature = "profiling", hotpath::measure)]
    fn sync_episode_selector(
        &self,
        player: &Player,
        streams: &StreamsBucket,
        ui: &slint::Weak<MainWindow>,
    ) {
        let meta_id = player
            .meta_item
            .as_ref()
            .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
            .map(|meta_item| meta_item.preview.id.clone());
        let Some(meta_id) = meta_id else {
            return;
        };
        let active_video_id = selected_player_video_id(player);

        let requested_season = {
            let mut session = lock_session(&self.session);
            if session.episode_selector_meta_id.as_deref() != Some(meta_id.as_str())
                || session.episode_selector_video_id.as_deref() != Some(active_video_id.as_str())
            {
                session.episode_selector_meta_id = Some(meta_id.clone());
                session.episode_selector_video_id = Some(active_video_id);
                session.episode_selector_season =
                    player.series_info.as_ref().map(|info| info.season as i32);
                session.episode_selector_fingerprint = None;
            }
            session.episode_selector_season
        };
        let Some(projection) =
            player_episode_selector_projection(player, streams, requested_season)
        else {
            let mut fingerprint = Fingerprint::new();
            fingerprint.str(&meta_id);
            fingerprint.bool(false);
            let fingerprint = fingerprint.finish();
            {
                let mut session = lock_session(&self.session);
                session.episode_selector_season = None;
                if session.episode_selector_fingerprint == Some(fingerprint) {
                    return;
                }
                session.episode_selector_fingerprint = Some(fingerprint);
            }
            let expected_video_id = selected_player_video_id(player);
            let session = self.session.clone();
            let ui_weak = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let selector_is_current = {
                    let session = lock_session(&session);
                    session.episode_selector_meta_id.as_deref() == Some(meta_id.as_str())
                        && session.episode_selector_video_id.as_deref()
                            == Some(expected_video_id.as_str())
                        && session.episode_selector_season.is_none()
                };
                if selector_is_current && let Some(ui) = ui_weak.upgrade() {
                    clear_player_episode_selector(&ui);
                }
            });
            return;
        };

        {
            let mut session = lock_session(&self.session);
            session.episode_selector_season = Some(projection.active_season);
            if session.episode_selector_fingerprint == Some(projection.fingerprint) {
                return;
            }
            session.episode_selector_fingerprint = Some(projection.fingerprint);
        }

        let expected_meta_id = projection.meta_id.clone();
        let expected_season = projection.active_season;
        let expected_video_id = projection.active_video_id.clone();
        let session = self.session.clone();
        let ui_weak = ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let selector_is_current = {
                let session = lock_session(&session);
                session.episode_selector_meta_id.as_deref() == Some(expected_meta_id.as_str())
                    && session.episode_selector_video_id.as_deref()
                        == Some(expected_video_id.as_str())
                    && session.episode_selector_season == Some(expected_season)
            };
            if selector_is_current && let Some(ui) = ui_weak.upgrade() {
                apply_player_episode_selector(&ui, &ui_weak, projection);
            }
        });
    }

    fn select_episode_season(
        &self,
        player: &Player,
        streams: &StreamsBucket,
        season: i32,
        ui: &slint::Weak<MainWindow>,
    ) {
        let Some(projection) = player_episode_selector_projection(player, streams, Some(season))
        else {
            return;
        };
        {
            let mut session = lock_session(&self.session);
            session.episode_selector_meta_id = Some(projection.meta_id);
            session.episode_selector_video_id = Some(projection.active_video_id.clone());
            session.episode_selector_season = Some(projection.active_season);
            session.episode_selector_fingerprint = None;
        }
        self.sync_episode_selector(player, streams, ui);
    }

    fn step_episode_season(
        &self,
        player: &Player,
        streams: &StreamsBucket,
        direction: i32,
        ui: &slint::Weak<MainWindow>,
    ) {
        let requested_season = lock_session(&self.session).episode_selector_season;
        let Some(projection) =
            player_episode_selector_projection(player, streams, requested_season)
        else {
            return;
        };
        let season = crate::models::details::adjacent_series_season(
            &projection.seasons,
            projection.active_season,
            direction,
        );
        self.select_episode_season(player, streams, season, ui);
    }

    /// What the player says is on. It changes while it's open: a name that comes
    /// in later, or the next episode. (This isn't the window's own thread.)
    fn sync_titles(
        &self,
        player: &Player,
        route_revision: u64,
        ui: &slint::Weak<MainWindow>,
        navigation: &NavigationController,
    ) {
        let title = {
            let model = self.core.model().ok();
            format_player_title(player, model.as_ref().map(|model| &model.ctx.library))
        };
        let titles = (route_revision, title, heading_and_line(player));
        let (about, facts) = about_and_facts(player);
        {
            let mut session = lock_session(&self.session);
            if session.last_titles.as_ref() == Some(&titles) {
                return;
            }
            session.last_titles = Some(titles.clone());
        }
        let (_, title, heading) = titles;
        let ui = ui.clone();
        let navigation = navigation.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui.upgrade() else { return };
            // (On the way to another channel it already says which.)
            if navigation.snapshot().revision != route_revision || crate::models::live::on_the_way() {
                return;
            }
            if let Some(title) = title {
                ui.set_player_title(title.into());
            }
            ui.set_player_about(about.into());
            ui.set_player_facts(facts.into());
            if let Some((heading, line)) = heading {
                ui.set_player_heading(heading.into());
                // (A channel has its programme there.)
                if !ui.get_player_live() {
                    ui.set_player_line(line.into());
                }
            }
        });
    }

    #[tracing::instrument(skip_all)]
    #[cfg_attr(feature = "profiling", hotpath::measure)]
    pub fn sync_player(
        &self,
        player: &Player,
        streams: &StreamsBucket,
        addon_names: &[(String, String)],
        ui: &slint::Weak<MainWindow>,
        navigation: &NavigationController,
    ) {
        // Per-model-update while the player is visible, so it is a `debug_span!`
        // for the same reason as the event loop's spans.
        let _span = tracing::debug_span!("sync_player").entered();
        if !navigation.is_player_visible() {
            return;
        }
        let route_revision = navigation.snapshot().revision;
        self.sync_statistics_poll(player);
        self.sync_titles(player, route_revision, ui, navigation);
        let Some(Loadable::Ready((stream_urls, converted))) = player.stream.as_ref() else {
            self.sync_episode_selector(player, streams, ui);
            if let Some(Loadable::Err(error)) = player.stream.as_ref() {
                show_player_error(ui, format!("Could not resolve this stream: {error}"));
            }
            return;
        };
        let Some(url) = youtube_watch_url(converted)
            .or_else(|| stream_urls.streaming_url.as_ref().map(ToString::to_string))
        else {
            show_player_error(
                ui,
                "This stream does not provide a playable URL.".to_owned(),
            );
            return;
        };

        let resume_at = resume_time(player);
        let video_id = selected_player_video_id(player);
        let pending_load = {
            let mut session = lock_session(&self.session);
            if navigation.snapshot().revision != route_revision || !navigation.is_player_visible() {
                return;
            }
            let chosen = session.chosen.take_if(|(stream, _)| {
                player.selected.as_ref().is_some_and(|now| now.stream == *stream)
            });
            if chosen.is_none()
                && session.url.as_deref() == Some(url.as_str())
                && session.video_id == video_id
            {
                None
            } else {
                if let Some(task) = session.tidb_task.take() {
                    task.abort();
                }
                if let Some(task) = session.recovery_task.take() {
                    task.abort();
                }
                session.recovery.reset_for_source();
                let preserve_end_timer = session.preserve_end_timer_for_next_load;
                session.preserve_end_timer_for_next_load = false;
                if !preserve_end_timer
                    && session.sleep_timer.as_ref().is_some_and(|timer| {
                        matches!(
                            timer.mode,
                            crate::player_features::SleepMode::EndOfCurrent
                                | crate::player_features::SleepMode::EndOfNext
                        )
                    })
                {
                    cancel_sleep_timer(&mut session);
                }
                session.playback_generation = session.playback_generation.wrapping_add(1);
                session.url = Some(url.clone());
                session.video_id = video_id;
                session.begin_subtitle_source();
                session.came = false;
                session.by_itself = chosen.is_some_and(|(_, by_itself)| by_itself);
                // (A channel is wherever it is now, not where it was left.)
                let start_at = session.stream_switch_position.take().or(resume_at).filter(|_| !crate::models::live::is_on());
                session.start_at = start_at;
                session.a_message = false;
                let opened = crate::film_link::for_mpv(&url);
                session.opened = Some(opened.clone());
                crate::subtitle_sync::restart();
                crate::subtitle_match::begin();
                session.last_time = start_at.unwrap_or_default().round().max(0.0) as u64;
                session.last_time_dispatch = None;
                session.last_paused = None;
                session.last_video_params = None;
                session.video_hash_resolved = false;
                session.cached_video_hash = None;
                session.load_requested_at = Some(Instant::now());
                session.last_discord_activity = None;
                session.last_discord_projection_at = None;
                session.last_discord_paused = None;
                session.tidb_fetched_id = None;
                session.tidb_segments.clear();
                Some((session.playback_generation, opened, start_at))
            }
        };
        if let Some((generation, url, start_at)) = pending_load {
            log_command(
                self.controller
                    .send(PlaybackCommand::SetAbLoop { a: None, b: None }),
            );
            self.thumbnails.begin_load(generation);
            send_or_show(
                &self.controller,
                PlaybackCommand::Load { url, start_at },
                ui,
            );
            let ui_for_update = ui.clone();
            let navigation_for_update = navigation.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if navigation_for_update.snapshot().revision != route_revision
                    || !navigation_for_update.is_player_visible()
                {
                    return;
                }
                if let Some(ui) = ui_for_update.upgrade() {
                    ui.set_player_error("".into());
                    ui.set_player_video_frame(slint::Image::default());
                    ui.set_player_has_video_frame(false);
                    ui.set_player_loading(true);
                    ui.set_player_buffering(false);
                    ui.set_player_buffering_percent(0.0);
                    ui.set_player_ab_loop_a(-1.0);
                    ui.set_player_ab_loop_b(-1.0);
                }
            });
        }
        self.sync_episode_selector(player, streams, ui);
        if !navigation.is_player_visible() {
            return;
        }
        let pending_subtitles = {
            let mut session = lock_session(&self.session);
            session.register_subtitles(collect_player_subtitles(player, addon_names));
            session.take_pending_subtitles()
        };
        send_external_subtitles(&self.controller, pending_subtitles, ui);
    }

    fn install_callbacks(
        &self,
        ui: &MainWindow,
        core: &Arc<Runtime<DesktopEnv, AppModel>>,
        navigation: NavigationController,
    ) {
        let pip_controller = Rc::new(RefCell::new(
            crate::player_features::PipController::default(),
        ));

        ui.on_player_activity({
            let bridge = self.clone();
            let weak_ui = ui.as_weak();
            move || {
                if let Some(ui) = weak_ui.upgrade() {
                    crate::player_habits::awake();
                    reset_autohide_timer(&ui, &bridge.autohide_task, &bridge.runtime_handle);
                }
            }
        });

        ui.on_player_toggle_pause({
            let controller = self.controller.clone();
            move || log_command(controller.send(PlaybackCommand::TogglePaused))
        });

        ui.on_player_seek({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let session = self.session.clone();
            let core = core.clone();
            move |progress| {
                let state = read_state(&state).clone();
                let time = state.duration * f64::from(progress.clamp(0.0, 1.0));
                log_command(controller.send(PlaybackCommand::SeekAbsolute(time)));
                lock_session(&session).last_time = time.round().max(0.0) as u64;
                dispatch_player(
                    &core,
                    ActionPlayer::Seek {
                        time: position::for_core(time),
                        duration: position::for_core(state.duration),
                        device: PLAYER_DEVICE.to_owned(),
                    },
                );
            }
        });

        ui.on_player_seek_relative({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let session = self.session.clone();
            let core = core.clone();
            move |seconds| {
                let state = read_state(&state).clone();
                let time = (state.time + f64::from(seconds)).clamp(0.0, state.duration.max(0.0));
                log_command(controller.send(PlaybackCommand::SeekRelative(f64::from(seconds))));
                lock_session(&session).last_time = time.round().max(0.0) as u64;
                dispatch_player(
                    &core,
                    ActionPlayer::Seek {
                        time: position::for_core(time),
                        duration: position::for_core(state.duration),
                        device: PLAYER_DEVICE.to_owned(),
                    },
                );
            }
        });

        ui.on_player_change_volume({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let weak = ui.as_weak();
            move |volume| {
                turned_to(volume);
                // (Another channel's sound is what is heard.)
                if weak.upgrade().is_some_and(|ui| crate::models::several::volume(&ui)) {
                    log_command(controller.send(PlaybackCommand::SetVolume(f64::from(volume))));
                    return;
                }
                if volume > 0.0 && read_state(&state).muted {
                    log_command(controller.send(PlaybackCommand::SetMuted(false)));
                }
                log_command(controller.send(PlaybackCommand::SetVolume(f64::from(volume))))
            }
        });

        ui.on_player_toggle_mute({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let weak = ui.as_weak();
            move || {
                // (Of several channels only one is heard, however fast it goes from one to the other.)
                let several = weak.upgrade().filter(crate::models::several::on).map(|ui| ui.global::<crate::Live>().get_heard() > 0);
                let muted = several.unwrap_or_else(|| !read_state(&state).muted);
                log_command(controller.send(PlaybackCommand::SetMuted(muted)));
            }
        });

        ui.on_player_change_audio({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let core = core.clone();
            move |index| {
                let track = usize::try_from(index)
                    .ok()
                    .and_then(|index| read_state(&state).audio_tracks.get(index).cloned());
                let track_id = track.as_ref().map(|track| track.id.clone());
                log_command(controller.send(PlaybackCommand::SetAudioTrack(track_id)));
                if let (Some(show), Some(language)) = (show_of(&core), track.as_ref().and_then(|track| track.language.clone())) {
                    crate::player_habits::chose(&show, |choice| choice.audio = Some(language));
                }
                update_stream_state(&core, |stream_state| {
                    stream_state.audio_track = track.map(|track| AudioTrack {
                        id: track.id,
                        language: track.language,
                    });
                });
            }
        });

        ui.on_player_change_subtitle({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let core = core.clone();
            move |index| {
                let track = usize::try_from(index)
                    .ok()
                    .and_then(|index| read_state(&state).subtitle_tracks.get(index).cloned());
                let track_id = track.as_ref().map(|track| track.id.clone());
                log_command(controller.send(PlaybackCommand::SetSubtitleTrack(track_id)));
                // (Subtitles that don't say their language are no choice of one.)
                let language = track.as_ref().map_or(Some(String::new()), |track| track.language.clone());
                if let (Some(show), Some(language)) = (show_of(&core), language) {
                    crate::player_habits::chose(&show, |choice| choice.subtitles = Some(language));
                }
                update_stream_state(&core, |stream_state| {
                    stream_state.subtitle_track = track.map(|track| SubtitleTrack {
                        id: track.id,
                        embedded: !track.external,
                        language: track.language,
                    });
                });
            }
        });

        ui.on_player_change_secondary_subtitle({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let weak = ui.as_weak();
            move |index| {
                let snapshot = read_state(&state).clone();
                let track_id = usize::try_from(index)
                    .ok()
                    .and_then(|index| snapshot.subtitle_tracks.get(index))
                    .map(|track| track.id.clone());
                if track_id.as_ref() == snapshot.active_subtitle_track.as_ref() {
                    queue_player_status(&weak, "Primary and secondary subtitles must be different");
                    return;
                }
                log_command(controller.send(PlaybackCommand::SetSecondarySubtitleTrack(track_id)));
            }
        });

        // By how much they were off. (Only for now: it isn't what somebody chose.)
        ui.on_player_sync_subtitles({
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            move |milliseconds| {
                log_command(controller.send(PlaybackCommand::SetSubtitleDelay(milliseconds as i64)));
                if let Some(ui) = weak.upgrade() {
                    ui.set_player_subtitle_delay_seconds(milliseconds / 1_000.0);
                }
            }
        });
        ui.on_player_stretch_subtitles({
            let controller = self.controller.clone();
            move |speed| log_command(controller.send(PlaybackCommand::SetSubtitleSpeed(f64::from(speed))))
        });
        ui.on_player_choose_subtitles({
            let controller = self.controller.clone();
            let state = self.state.clone();
            move |link| {
                let track = read_state(&state).subtitle_tracks.iter().find(|track| track.source_url.as_deref() == Some(link.as_str())).map(|track| track.id.clone());
                if let Some(track) = track {
                    log_command(controller.send(PlaybackCommand::SetSubtitleTrack(Some(track))));
                }
            }
        });

        ui.on_player_change_subtitle_delay({
            let controller = self.controller.clone();
            let core = core.clone();
            move |seconds| {
                let milliseconds = (f64::from(seconds) * 1_000.0).round() as i64;
                log_command(controller.send(PlaybackCommand::SetSubtitleDelay(milliseconds)));
                update_stream_state(&core, |stream_state| {
                    stream_state.subtitle_delay = Some(milliseconds);
                });
            }
        });

        ui.on_player_change_subtitle_size({
            let controller = self.controller.clone();
            let core = core.clone();
            move |percent| {
                let percent = percent.clamp(50.0, 250.0);
                log_command(controller.send(PlaybackCommand::SetSubtitleScale(
                    f64::from(percent) / 100.0,
                )));
                update_stream_state(&core, |stream_state| {
                    stream_state.subtitle_size = Some(percent);
                });
            }
        });

        ui.on_player_subtitles_lifted({
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    place_subtitles(&ui, &controller);
                }
            }
        });

        ui.on_player_change_subtitle_offset({
            let controller = self.controller.clone();
            let core = core.clone();
            let weak = ui.as_weak();
            move |percent| {
                let percent = percent.clamp(0.0, 100.0);
                if let Some(ui) = weak.upgrade() {
                    ui.set_player_subtitle_offset_percent(percent);
                    place_subtitles(&ui, &controller);
                }
                update_stream_state(&core, |stream_state| {
                    stream_state.subtitle_offset = Some(percent);
                });
            }
        });

        ui.on_player_change_secondary_subtitle_size({
            let controller = self.controller.clone();
            move |percent| {
                let percent = percent.clamp(50.0, 200.0);
                log_command(controller.send(PlaybackCommand::SetSecondarySubtitleScale(
                    f64::from(percent) / 100.0,
                )));
            }
        });

        ui.on_player_change_secondary_subtitle_offset({
            let controller = self.controller.clone();
            move |percent| {
                let percent = percent.clamp(0.0, 100.0);
                log_command(
                    controller.send(PlaybackCommand::SetSecondarySubtitlePosition(f64::from(
                        100.0 - percent,
                    ))),
                );
            }
        });

        ui.on_player_change_audio_delay({
            let controller = self.controller.clone();
            let core = core.clone();
            move |seconds| {
                let milliseconds = (f64::from(seconds) * 1_000.0).round() as i64;
                log_command(controller.send(PlaybackCommand::SetAudioDelay(milliseconds)));
                update_stream_state(&core, |stream_state| {
                    stream_state.audio_delay = Some(milliseconds);
                });
            }
        });

        ui.on_player_change_speed({
            let controller = self.controller.clone();
            let core = core.clone();
            move |speed| {
                log_command(controller.send(PlaybackCommand::SetSpeed(f64::from(speed))));
                update_stream_state(&core, |stream_state| {
                    stream_state.playback_speed = Some(speed);
                });
            }
        });

        ui.on_player_change_video_scale({
            let controller = self.controller.clone();
            move |mode| {
                let mode = u8::try_from(mode).unwrap_or_default() % 3;
                log_command(controller.send(PlaybackCommand::SetVideoScale(mode)));
            }
        });

        ui.on_player_change_shader_preset({
            let controller = self.controller.clone();
            let ui_weak = ui.as_weak();
            let shader_coordinator = self.shaders.clone();
            move |preset_idx| {
                let preset = crate::shaders::preset_from_ui(preset_idx);
                let update = {
                    let mut coordinator = lock_shader_coordinator(&shader_coordinator);
                    coordinator.select(preset)
                };
                let Some(update) = update else {
                    return;
                };
                dispatch_shader_update(&controller, &ui_weak, update);

                let mut cfg = crate::config::load_config();
                cfg.active_shader_preset = preset as u8;
                cfg.shaders_enabled = preset != crate::shaders::ShaderPreset::Off;
                crate::config::save_config(&cfg);
            }
        });

        {
            let config = crate::config::load_config();
            ui.set_player_louder_voices(config.louder_voices);
            ui.set_player_night_sound(config.night_sound);
            log_command(self.controller.send(PlaybackCommand::SetSound { voices: config.louder_voices, night: config.night_sound }));
        }
        ui.on_player_change_sound({
            let controller = self.controller.clone();
            let ui_weak = ui.as_weak();
            move |voices, night| {
                log_command(controller.send(PlaybackCommand::SetSound { voices, night }));
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_player_louder_voices(voices);
                    ui.set_player_night_sound(night);
                }
                let mut config = crate::config::load_config();
                config.louder_voices = voices;
                config.night_sound = night;
                crate::config::save_config(&config);
            }
        });
        ui.on_player_show_subtitles({
            let controller = self.controller.clone();
            move |shown| log_command(controller.send(PlaybackCommand::ShowSubtitles(shown)))
        });
        ui.on_player_chapters_opened({
            let (thumbnails, session, state) = (self.thumbnails.clone(), self.session.clone(), self.state.clone());
            move || {
                let chapters = read_state(&state).chapters.clone();
                let generation = lock_session(&session).playback_generation;
                thumbnails.pictures(generation, chapters.iter().map(|chapter| chapter.start).collect());
            }
        });
        ui.set_player_ambient_light(i32::from(crate::config::load_config().ambient_light.min(2)));
        ui.on_player_change_ambient_light({
            let ui_weak = ui.as_weak();
            move |light| {
                let light = light.clamp(0, 2);
                if let Some(ui) = ui_weak.upgrade() {
                    ui.set_player_ambient_light(light);
                    ui.window().request_redraw();
                }
                let mut cfg = crate::config::load_config();
                cfg.ambient_light = light as u8;
                crate::config::save_config(&cfg);
            }
        });

        ui.on_player_set_ab_loop_point({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let weak = ui.as_weak();
            move |action| {
                let snapshot = read_state(&state).clone();
                let time = snapshot.time.max(0.0);
                let (a, b) = match action {
                    0 => {
                        let b = snapshot.ab_loop_b.filter(|b| *b - time >= 0.25);
                        (Some(time), b)
                    }
                    1 => {
                        let Some(a) = snapshot.ab_loop_a else {
                            queue_player_status(&weak, "Set point A before point B");
                            return;
                        };
                        if time - a < 0.25 {
                            queue_player_status(
                                &weak,
                                "Point B must be at least 0.25 seconds after A",
                            );
                            return;
                        }
                        (Some(a), Some(time))
                    }
                    2 => (None, None),
                    _ => return,
                };
                log_command(controller.send(PlaybackCommand::SetAbLoop { a, b }));
            }
        });

        ui.on_player_set_sleep_timer({
            let controller = self.controller.clone();
            let session = self.session.clone();
            let runtime_handle = self.runtime_handle.clone();
            let weak = ui.as_weak();
            move |value| {
                let mode = crate::player_features::SleepMode::from_ui_value(value);
                {
                    let mut current = lock_session(&session);
                    cancel_sleep_timer(&mut current);
                }
                let Some(mode) = mode else {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_player_sleep_timer_label("".into());
                        ui.set_player_status_message("Sleep timer cancelled".into());
                    }
                    return;
                };

                let timer = crate::player_features::SleepTimerState::new(mode);
                let cancellation = timer.cancellation.clone();
                let label = timer.mode.label();
                lock_session(&session).sleep_timer = Some(timer);
                if let Some(ui) = weak.upgrade() {
                    ui.set_player_sleep_timer_label(label.into());
                    ui.set_player_status_message("Sleep timer set".into());
                }

                let crate::player_features::SleepMode::After(duration) = mode else {
                    return;
                };
                let controller = controller.clone();
                let session_for_task = session.clone();
                let weak_for_task = weak.clone();
                let task = runtime_handle.spawn(async move {
                    tokio::select! {
                        _ = cancellation.cancelled() => return,
                        _ = tokio::time::sleep(duration) => {}
                    }
                    log_command(controller.send(PlaybackCommand::SetPaused(true)));
                    {
                        let mut current = lock_session(&session_for_task);
                        current.sleep_timer = None;
                        current.sleep_task = None;
                    }
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak_for_task.upgrade() {
                            ui.set_player_sleep_timer_label("".into());
                            ui.set_player_status_message("Sleep timer finished".into());
                        }
                    });
                });
                lock_session(&session).sleep_task = Some(task);
            }
        });

        ui.on_player_capture_frame({
            let controller = self.controller.clone();
            let directory = self.capture_directory.clone();
            let sequence = self.capture_sequence.clone();
            let weak = ui.as_weak();
            move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let request_id = sequence.fetch_add(1, Ordering::Relaxed);
                let episode = ui.get_player_active_video_id();
                let path = crate::player_features::capture_path(
                    directory.as_path(),
                    ui.get_player_title().as_str(),
                    (!episode.is_empty()).then_some(episode.as_str()),
                    chrono::Utc::now(),
                    request_id,
                );
                log_command(controller.send(PlaybackCommand::CaptureFrame {
                    request_id,
                    path,
                    include_subtitles: true,
                }));
            }
        });

        ui.on_player_reveal_last_capture({
            let session = self.session.clone();
            move || {
                let path = lock_session(&session).last_capture_path.clone();
                let Some(path) = path else {
                    return;
                };
                let reveal_target = path.parent().unwrap_or(path.as_path());
                if let Err(error) = open::that(reveal_target) {
                    tracing::error!(%error, path = %reveal_target.display(), "failed to reveal frame capture");
                }
            }
        });

        ui.on_player_cycle_hdr_mode({
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let (mode, index) = match ui.get_player_hdr_mode() {
                    0 => (HdrMode::Passthrough, 1),
                    1 => (HdrMode::ToneMap, 2),
                    2 => (HdrMode::Disabled, 3),
                    _ => (HdrMode::Auto, 0),
                };
                ui.set_player_hdr_mode(index);
                log_command(controller.send(PlaybackCommand::SetHdrMode(mode)));
            }
        });

        ui.on_player_toggle_pip({
            let weak = ui.as_weak();
            let pip_controller = pip_controller.clone();
            move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let aspect = f64::from(ui.get_player_video_aspect());
                let active = ui
                    .window()
                    .with_winit_window(|window| {
                        pip_controller.borrow_mut().toggle(window, aspect)
                    })
                    .unwrap_or(false);
                ui.set_player_pip_active(active);
                ui.set_is_fullscreen(crate::window_controls::is_fullscreen(&ui));
                ui.invoke_close_player_menus();
            }
        });

        ui.on_player_pip_size({
            let weak = ui.as_weak();
            let pip_controller = pip_controller.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    let _ = ui.window().with_winit_window(|window| {
                        pip_controller.borrow_mut().next_size(window);
                    });
                }
            }
        });

        ui.on_player_retry_playback({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let session = self.session.clone();
            let weak = ui.as_weak();
            move || {
                let snapshot = read_state(&state).clone();
                let (url, last_time) = {
                    let mut current = lock_session(&session);
                    let Some(url) = current.url.clone() else {
                        return;
                    };
                    let opened = crate::film_link::for_mpv(&url);
                    current.opened = Some(opened.clone());
                    current.load_requested_at = Some(Instant::now());
                    (opened, current.last_time)
                };
                let start_at = goes_on_at(last_time, snapshot.duration > 0.0);
                if let Some(ui) = weak.upgrade() {
                    ui.set_player_error("".into());
                    ui.set_player_loading(true);
                    ui.set_player_status_message("Trying Again…".into());
                }
                log_command(controller.send(PlaybackCommand::Load { url, start_at }));
            }
        });

        ui.on_player_choose_another_stream({
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_player_close();
                }
            }
        });

        ui.on_player_return_to_details({
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_detail_in_stream_view(false);
                    ui.invoke_player_close();
                }
            }
        });

        ui.on_player_seek_hover({
            let state = self.state.clone();
            let thumbnails = self.thumbnails.clone();
            move |progress| {
                let duration = read_state(&state).duration;
                thumbnails.hover(progress, duration);
            }
        });

        ui.on_player_seek_leave({
            let thumbnails = self.thumbnails.clone();
            move || thumbnails.leave()
        });

        ui.on_player_copy_stream_link({
            let session = self.session.clone();
            move || {
                let url = lock_session(&session).url.clone();
                let Some(url) = url else {
                    tracing::warn!("cannot copy stream link before a stream is loaded");
                    return;
                };
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(url)) {
                    Ok(()) => tracing::info!("stream link copied to clipboard"),
                    Err(error) => tracing::error!(%error, "failed to copy stream link"),
                }
            }
        });

        ui.on_player_copy_magnet_link({
            let core = core.clone();
            move || {
                let link = core.model().ok().and_then(|model| {
                    let selected = model.player.selected.as_ref()?;
                    let deep_links = stremio_core::deep_links::StreamDeepLinks::from((
                        &selected.stream,
                        model.streaming_server.base_url.as_ref(),
                        &model.ctx.profile.settings,
                    ));
                    deep_links.external_player.magnet.clone().or_else(|| {
                        if let StreamSource::Torrent { info_hash, .. } = &selected.stream.source {
                            Some(format!("magnet:?xt=urn:btih:{}", hex::encode(info_hash)))
                        } else {
                            None
                        }
                    })
                });
                let Some(link) = link else {
                    tracing::warn!("no magnet link is available for the current stream");
                    return;
                };
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(link)) {
                    Ok(()) => tracing::info!("magnet link copied to clipboard"),
                    Err(error) => tracing::error!(%error, "failed to copy magnet link"),
                }
            }
        });

        ui.on_player_open_external_player({
            let session = self.session.clone();
            let core = core.clone();
            let weak = ui.as_weak();
            move || {
                let url = lock_session(&session).url.clone();
                let (Some(ui), Some(url)) = (weak.upgrade(), url) else {
                    tracing::warn!("cannot open an external player before a stream is loaded");
                    return;
                };
                let chosen = core
                    .model()
                    .ok()
                    .and_then(|model| model.ctx.profile.settings.player_type.clone());
                let url = playback_mpv::for_others(&url);
                match crate::other_player::play(chosen.as_deref(), &url) {
                    Ok(()) if !ui.get_player_paused() => ui.invoke_player_toggle_pause(),
                    Ok(()) => {}
                    Err(words) => ui.set_notice(words.into()),
                }
            }
        });

        ui.on_player_refresh_cast_devices({
            let core = core.clone();
            move || {
                core.dispatch(RuntimeAction {
                    field: Some(AppModelField::StreamingServer),
                    action: Action::StreamingServer(ActionStreamingServer::RefreshPlaybackDevices),
                });
            }
        });

        ui.on_player_cast_device({
            let core = core.clone();
            let session = self.session.clone();
            move |device| {
                let session = lock_session(&session);
                let Some(source) = session.url.as_deref().map(playback_mpv::for_others) else {
                    tracing::warn!("cannot cast before a stream is loaded");
                    return;
                };
                let time = Some(session.last_time);
                drop(session);
                core.dispatch(RuntimeAction {
                    field: Some(AppModelField::StreamingServer),
                    action: Action::StreamingServer(ActionStreamingServer::PlayOnDevice(
                        PlayOnDeviceArgs {
                            device: device.to_string(),
                            source,
                            time,
                        },
                    )),
                });
            }
        });

        ui.on_player_season_changed({
            let bridge = self.clone();
            let core = core.clone();
            let weak = ui.as_weak();
            move |season| {
                let snapshot = core
                    .model()
                    .ok()
                    .map(|model| (model.player.clone(), model.ctx.streams.clone()));
                if let Some((player, streams)) = snapshot {
                    bridge.select_episode_season(&player, &streams, season, &weak);
                }
            }
        });

        ui.on_player_season_step({
            let bridge = self.clone();
            let core = core.clone();
            let weak = ui.as_weak();
            move |direction| {
                let snapshot = core
                    .model()
                    .ok()
                    .map(|model| (model.player.clone(), model.ctx.streams.clone()));
                if let Some((player, streams)) = snapshot {
                    bridge.step_episode_season(&player, &streams, direction, &weak);
                }
            }
        });

        ui.on_player_toggle_episode_watched({
            let core = core.clone();
            move |video_id| {
                let selection = core.model().ok().and_then(|model| {
                    let player = &model.player;
                    let meta_item = player
                        .meta_item
                        .as_ref()?
                        .content
                        .as_ref()
                        .and_then(Loadable::ready)?;
                    let video = meta_item
                        .videos
                        .iter()
                        .find(|video| video.id == video_id.as_str())?
                        .clone();
                    let watched = player
                        .watched
                        .as_ref()
                        .map(|watched| watched.get_video(&video.id))
                        .unwrap_or_default();
                    Some((video, !watched))
                });
                if let Some((video, watched)) = selection {
                    dispatch_player(&core, ActionPlayer::MarkVideoAsWatched(video, watched));
                }
            }
        });

        ui.on_player_mark_season_watched({
            let core = core.clone();
            move |season| {
                if season <= 0 {
                    return;
                }
                let season_u32 = season as u32;
                let selection = core.model().ok().and_then(|model| {
                    let player = &model.player;
                    let meta_item = player
                        .meta_item
                        .as_ref()?
                        .content
                        .as_ref()
                        .and_then(Loadable::ready)?;
                    let season_videos: Vec<_> = meta_item
                        .videos
                        .iter()
                        .filter(|v| {
                            v.series_info
                                .as_ref()
                                .map(|info| info.season == season_u32)
                                .unwrap_or(false)
                        })
                        .cloned()
                        .collect();
                    if season_videos.is_empty() {
                        return None;
                    }
                    let all_watched = season_videos.iter().all(|v| {
                        player
                            .watched
                            .as_ref()
                            .map(|w| w.get_video(&v.id))
                            .unwrap_or_default()
                    });
                    Some((season_videos, !all_watched))
                });
                if let Some((videos, target_watched)) = selection {
                    for video in videos {
                        dispatch_player(
                            &core,
                            ActionPlayer::MarkVideoAsWatched(video, target_watched),
                        );
                    }
                }
            }
        });

        ui.on_player_next_soon({
            let core = core.clone();
            move || {
                let next = core.model().ok().and_then(|model| {
                    if !model.ctx.profile.settings.binge_watching {
                        return None;
                    }
                    match &model.player.next_stream.as_ref()?.source {
                        StreamSource::Url { url } => Some(url.clone()),
                        _ => None,
                    }
                });
                if let Some(url) = next {
                    tokio::spawn(async move { crate::film_link::find(url.as_str()).await });
                }
            }
        });

        ui.on_player_next_episode({
            let core = core.clone();
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            let statistics_poll = self.statistics_poll.clone();
            let session = self.session.clone();
            let navigation = navigation.clone();
            let discord_rpc = self.discord_rpc.clone();
            let thumbnails = self.thumbnails.clone();
            let pip_controller = pip_controller.clone();
            move || {
                if play_next(&core) {
                    return;
                }
                let selection = core.model().ok().and_then(|model| {
                    let player = &model.player;
                    let next_video = player.next_video.as_ref()?;
                    let video_id = next_video.id.clone();
                    let meta_id = player
                        .meta_item
                        .as_ref()?
                        .content
                        .as_ref()
                        .and_then(Loadable::ready)?
                        .preview
                        .id
                        .clone();
                    let saved_stream = model
                        .ctx
                        .streams
                        .items
                        .get(&StreamsItemKey {
                            meta_id: meta_id.clone(),
                            video_id: video_id.clone(),
                        })
                        .cloned();
                    let (season, index) = player
                        .meta_item
                        .as_ref()
                        .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
                        .and_then(|meta_item| {
                            meta_item
                                .videos
                                .iter()
                                .enumerate()
                                .find(|(_, video)| video.id == video_id)
                        })
                        .map(|(idx, video)| {
                            let s = video.series_info.as_ref().map(|info| info.season as i32);
                            (s, idx as i32)
                        })
                        .unwrap_or((None, 0));
                    Some((meta_id, video_id, saved_stream, season, index))
                });
                let Some((meta_id, video_id, saved_stream, season, index)) = selection else {
                    return;
                };
                if let (Some(ui), Some(saved_stream)) = (weak.upgrade(), saved_stream) {
                    crate::deep_link::open_saved_stream(&ui, &core, &navigation, saved_stream);
                    return;
                }

                unload_player(
                    &controller,
                    &core,
                    &statistics_poll,
                    &session,
                    &discord_rpc,
                    &thumbnails,
                );
                if let Some(ui) = weak.upgrade() {
                    if !navigation.is_player_visible() {
                        return;
                    }
                    let _ = ui.window().with_winit_window(|window| {
                        pip_controller.borrow_mut().exit(window, false);
                    });
                    ui.set_player_pip_active(false);
                    if let Some(season) = season {
                        ui.set_detail_active_season(season);
                        ui.invoke_details_season_changed(season);
                    }
                    navigation.dispatch_and_project(
                        &ui,
                        NavigationIntent::OpenDetails { media_id: meta_id },
                    );
                    ui.set_player_active_episode_idx(index);
                    ui.set_detail_active_episode_idx(index);
                    ui.invoke_details_episode_changed(index, video_id.into());
                    ui.set_player_loading(false);
                    ui.set_player_buffering(false);
                    ui.set_player_has_video_frame(false);
                    ui.set_player_video_frame(slint::Image::default());
                    clear_player_episode_selector(&ui);
                    if crate::window_controls::is_fullscreen(&ui) {
                        crate::window_controls::set_fullscreen(&ui, false);
                    }
                }
            }
        });

        ui.on_player_play_saved_episode({
            let core = core.clone();
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            let statistics_poll = self.statistics_poll.clone();
            let session = self.session.clone();
            let navigation = navigation.clone();
            let discord_rpc = self.discord_rpc.clone();
            let thumbnails = self.thumbnails.clone();
            let pip_controller = pip_controller.clone();
            move |video_id| {
                let video_id = video_id.to_string();
                let selection = core.model().ok().and_then(|model| {
                    let player = &model.player;
                    let is_current = selected_player_video_id(player) == video_id;
                    let is_next = player
                        .next_video
                        .as_ref()
                        .is_some_and(|video| video.id == video_id);
                    let meta_id = player
                        .meta_item
                        .as_ref()?
                        .content
                        .as_ref()
                        .and_then(Loadable::ready)?
                        .preview
                        .id
                        .clone();
                    let saved_stream = model
                        .ctx
                        .streams
                        .items
                        .get(&StreamsItemKey {
                            meta_id: meta_id.clone(),
                            video_id: video_id.clone(),
                        })
                        .cloned();
                    let (season, index) = player
                        .meta_item
                        .as_ref()
                        .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
                        .and_then(|meta_item| {
                            meta_item
                                .videos
                                .iter()
                                .enumerate()
                                .find(|(_, video)| video.id == video_id)
                        })
                        .map(|(idx, video)| {
                            let s = video.series_info.as_ref().map(|info| info.season as i32);
                            (s, idx as i32)
                        })
                        .unwrap_or((None, 0));
                    Some((is_current, is_next, meta_id, saved_stream, season, index))
                });
                let Some((is_current, is_next, meta_id, saved_stream, season, index)) = selection
                else {
                    return;
                };
                if is_current {
                    return;
                }
                if is_next && play_next(&core) {
                    return;
                }
                if let (Some(ui), Some(saved_stream)) = (weak.upgrade(), saved_stream) {
                    crate::deep_link::open_saved_stream(&ui, &core, &navigation, saved_stream);
                    return;
                }

                // Fallback: If no saved stream or play_next returned false, switch to Details for this episode
                unload_player(
                    &controller,
                    &core,
                    &statistics_poll,
                    &session,
                    &discord_rpc,
                    &thumbnails,
                );
                if let Some(ui) = weak.upgrade() {
                    if !navigation.is_player_visible() {
                        return;
                    }
                    let _ = ui.window().with_winit_window(|window| {
                        pip_controller.borrow_mut().exit(window, false);
                    });
                    ui.set_player_pip_active(false);
                    if let Some(season) = season {
                        ui.set_detail_active_season(season);
                        ui.invoke_details_season_changed(season);
                    }
                    navigation.dispatch_and_project(
                        &ui,
                        NavigationIntent::OpenDetails { media_id: meta_id },
                    );
                    ui.set_player_active_episode_idx(index);
                    ui.set_detail_active_episode_idx(index);
                    ui.invoke_details_episode_changed(index, video_id.into());
                    ui.set_player_loading(false);
                    ui.set_player_buffering(false);
                    ui.set_player_has_video_frame(false);
                    ui.set_player_video_frame(slint::Image::default());
                    clear_player_episode_selector(&ui);
                    if crate::window_controls::is_fullscreen(&ui) {
                        crate::window_controls::set_fullscreen(&ui, false);
                    }
                }
            }
        });

        ui.on_player_play_episode({
            let core = core.clone();
            let controller = self.controller.clone();
            let weak = ui.as_weak();
            let statistics_poll = self.statistics_poll.clone();
            let session = self.session.clone();
            let navigation = navigation.clone();
            let discord_rpc = self.discord_rpc.clone();
            let thumbnails = self.thumbnails.clone();
            let pip_controller = pip_controller.clone();
            move |index, video_id| {
                let video_id = video_id.to_string();
                let selection = core.model().ok().map(|model| {
                    let player = &model.player;
                    let is_current = selected_player_video_id(player) == video_id;
                    let is_next = player
                        .next_video
                        .as_ref()
                        .is_some_and(|video| video.id == video_id);
                    let meta_id = player
                        .meta_item
                        .as_ref()
                        .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
                        .map(|meta_item| meta_item.preview.id.clone());
                    let season = player
                        .meta_item
                        .as_ref()
                        .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
                        .and_then(|meta_item| {
                            meta_item.videos.iter().find(|video| video.id == video_id)
                        })
                        .and_then(|video| video.series_info.as_ref())
                        .map(|info| info.season as i32);
                    (is_current, is_next, meta_id, season)
                });
                let (is_current, is_next, meta_id, season) = selection.unwrap_or_default();
                if is_current {
                    return;
                }
                if is_next && play_next(&core) {
                    return;
                }

                unload_player(
                    &controller,
                    &core,
                    &statistics_poll,
                    &session,
                    &discord_rpc,
                    &thumbnails,
                );
                if let Some(ui) = weak.upgrade() {
                    if !navigation.is_player_visible() {
                        return;
                    }
                    let _ = ui.window().with_winit_window(|window| {
                        pip_controller.borrow_mut().exit(window, false);
                    });
                    ui.set_player_pip_active(false);
                    if let Some(season) = season {
                        ui.set_detail_active_season(season);
                        ui.invoke_details_season_changed(season);
                    }
                    if let Some(meta_id) = meta_id {
                        navigation.dispatch_and_project(
                            &ui,
                            NavigationIntent::OpenDetails { media_id: meta_id },
                        );
                    } else {
                        navigation.dispatch_and_project(&ui, NavigationIntent::Back);
                    }
                    ui.set_player_active_episode_idx(index);
                    ui.set_detail_active_episode_idx(index);
                    ui.invoke_details_episode_changed(index, video_id.into());
                    ui.set_player_loading(false);
                    ui.set_player_buffering(false);
                    ui.set_player_has_video_frame(false);
                    ui.set_player_video_frame(slint::Image::default());
                    clear_player_episode_selector(&ui);
                    if crate::window_controls::is_fullscreen(&ui) {
                        crate::window_controls::set_fullscreen(&ui, false);
                    }
                }
            }
        });

        ui.on_player_close({
            let controller = self.controller.clone();
            let core = core.clone();
            let weak = ui.as_weak();
            let statistics_poll = self.statistics_poll.clone();
            let session = self.session.clone();
            let navigation = navigation.clone();
            let discord_rpc = self.discord_rpc.clone();
            let media_session = self.media_session.clone();
            let autohide_task = self.autohide_task.clone();
            let thumbnails = self.thumbnails.clone();
            let pip_controller = pip_controller.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    crate::models::several::clear(&ui);
                }
                // A channel plays on in the corner, until that is closed too.
                if let Some(ui) = weak.upgrade()
                    && navigation.is_player_visible()
                    && ui.get_player_live()
                    && ui.get_player_has_video_frame()
                    && !ui.get_player_pip_active()
                    && crate::models::live::opened_here(navigation.snapshot().open_title().filter(|_| crate::config::load_config().live_corner))
                {
                    if let Some(handle) = lock_autohide_task(&autohide_task).take() {
                        handle.abort();
                    }
                    crate::models::live::mini(&ui, false);
                    navigation.dispatch_and_project(&ui, NavigationIntent::Back);
                    ui.invoke_close_player_menus();
                    set_player_cursor_hidden(&ui, false);
                    if crate::window_controls::is_fullscreen(&ui) {
                        crate::window_controls::set_fullscreen(&ui, false);
                        ui.set_is_fullscreen(false);
                    }
                    ui.set_live_corner(true);
                    ui.invoke_navigation_back();
                    return;
                }
                let cornered = weak.upgrade().is_some_and(|ui| {
                    let cornered = ui.get_live_corner() && !navigation.is_player_visible();
                    if cornered {
                        ui.set_live_corner(false);
                        ui.set_player_has_video_frame(false);
                        ui.set_player_video_frame(slint::Image::default());
                    }
                    cornered
                });
                crate::playlists::closed();
                // Release the OS media controls and wake lock up front, so an exit
                // that emits no further playback state can't strand either.
                media_session.clear();
                crate::taskbar_media::set_state(crate::taskbar_media::ButtonState::Hidden);
                let mut was_channel = false;
                if !navigation.is_player_visible() && !cornered {
                    return;
                }
                if !cornered && let Some(ui) = weak.upgrade() {
                    was_channel = ui.get_player_has_video_frame();
                    let _ = ui.window().with_winit_window(|window| {
                        pip_controller.borrow_mut().exit(window, false);
                    });
                    ui.set_player_pip_active(false);
                    navigation.dispatch_and_project(&ui, NavigationIntent::Back);
                    was_channel &= crate::models::live::opened_here(navigation.snapshot().open_title());
                    ui.invoke_close_player_menus();
                    // Never leave the player with the pointer hidden after exit.
                    set_player_cursor_hidden(&ui, false);
                    ui.set_player_loading(false);
                    ui.set_player_buffering(false);
                    ui.set_player_has_video_frame(false);
                    ui.set_player_video_frame(slint::Image::default());
                    clear_player_episode_selector(&ui);
                    if crate::window_controls::is_fullscreen(&ui) {
                        crate::window_controls::set_fullscreen(&ui, false);
                        ui.set_is_fullscreen(false);
                    }
                }
                if let Some(handle) = lock_autohide_task(&autohide_task).take() {
                    handle.abort();
                }
                unload_player(
                    &controller,
                    &core,
                    &statistics_poll,
                    &session,
                    &discord_rpc,
                    &thumbnails,
                );
                // (A channel goes back to the channels, not to a page about it.)
                if was_channel && let Some(ui) = weak.upgrade() {
                    ui.invoke_navigation_back();
                }
            }
        });

        ui.on_player_skip_segment({
            let controller = self.controller.clone();
            let state = self.state.clone();
            let session = self.session.clone();
            let core = core.clone();
            move || {
                let state_val = read_state(&state).clone();
                let mut session_lock = lock_session(&session);
                let active_segment = crate::theintrodb::check_active_segment(
                    state_val.time,
                    &session_lock.tidb_segments,
                )
                .map(|segment| (segment.segment_type.as_str(), segment.end_secs));

                if let Some((segment_type, end_secs)) = active_segment {
                    tracing::info!(%segment_type, end_secs, "skipping TheIntroDB segment");
                    log_command(controller.send(PlaybackCommand::SeekAbsolute(end_secs)));
                    session_lock.last_time = end_secs.round().max(0.0) as u64;
                    dispatch_player(
                        &core,
                        ActionPlayer::Seek {
                            time: position::for_core(end_secs),
                            duration: position::for_core(state_val.duration),
                            device: PLAYER_DEVICE.to_owned(),
                        },
                    );
                } else if let Some((chapter_kind, end_secs)) = embedded_chapter_skip(&state_val) {
                    tracing::info!(?chapter_kind, end_secs, "skipping embedded chapter");
                    log_command(controller.send(PlaybackCommand::SeekAbsolute(end_secs)));
                    session_lock.last_time = end_secs.round().max(0.0) as u64;
                    dispatch_player(
                        &core,
                        ActionPlayer::Seek {
                            time: position::for_core(end_secs),
                            duration: position::for_core(state_val.duration),
                            device: PLAYER_DEVICE.to_owned(),
                        },
                    );
                }
            }
        });

        ui.on_player_toggle_fullscreen({
            let weak = ui.as_weak();
            let pip_controller = pip_controller.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    let small = pip_controller.borrow().is_active();
                    if small {
                        let _ = ui.window().with_winit_window(|window| {
                            pip_controller.borrow_mut().exit(window, false);
                        });
                        ui.set_player_pip_active(false);
                    }
                    let fs = small || !crate::window_controls::is_fullscreen(&ui);
                    crate::window_controls::set_fullscreen(&ui, fs);
                }
            }
        });
    }

    fn sync_statistics_poll(&self, player: &Player) {
        let request = player.selected.as_ref().and_then(|selected| {
            let StreamSource::Torrent {
                info_hash,
                file_idx,
                ..
            } = &selected.stream.source
            else {
                return None;
            };
            Some(StatisticsRequest {
                info_hash: info_hash.iter().map(|byte| format!("{byte:02x}")).collect(),
                file_idx: file_idx.unwrap_or_default(),
            })
        });
        let Some(request) = request else {
            self.cancel_statistics_poll();
            return;
        };
        let key = (request.info_hash.clone(), request.file_idx);
        {
            let current = lock_statistics_poll(&self.statistics_poll);
            if current.as_ref().is_some_and(|poll| poll.key == key) {
                return;
            }
        }
        self.cancel_statistics_poll();
        let cancellation = CancellationToken::new();
        *lock_statistics_poll(&self.statistics_poll) = Some(StatisticsPoll {
            key,
            cancellation: cancellation.clone(),
        });
        let core_request = request.clone();
        let core = self.core.clone();
        self.runtime_handle.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = cancellation.cancelled() => break,
                    _ = interval.tick() => core.dispatch(RuntimeAction {
                        field: None,
                        action: Action::StreamingServer(
                            ActionStreamingServer::GetStatistics(core_request.clone())
                        ),
                    }),
                }
            }
        });
    }

    fn cancel_statistics_poll(&self) {
        cancel_statistics_poll(&self.statistics_poll);
    }

    pub fn set_thumbnail_previews_enabled(&self, enabled: bool) {
        let current_source = if enabled && read_state(&self.state).loaded {
            let session = lock_session(&self.session);
            session.opened.as_ref().map(|url| ThumbnailSource {
                generation: session.playback_generation,
                url: url.clone(),
                initial_position: session.last_time as f64,
                wait: false,
            })
        } else {
            None
        };
        self.thumbnails.set_enabled(enabled, current_source);
    }

    /// Preserve same-media playback state across an explicit in-player source
    /// change. The next resolved URL consumes this snapshot exactly once.
    pub fn prepare_stream_switch(&self) {
        let state = read_state(&self.state).clone();
        let mut session = lock_session(&self.session);
        // One that isn't there has no time of its own: then where it was, or was to start.
        let at = if session.a_message {
            session.start_at
        } else if session.came && state.loaded {
            Some(state.time.max(0.0))
        } else {
            goes_on_at(session.last_time, false)
        };
        session.stream_switch_position = at;
        session.pending_pause_restore = (session.came && state.loaded).then_some(state.paused);
        session.last_time = at.unwrap_or_default().round() as u64;
        session.recovery.reset_for_source();
    }

    /// Tells the player which source is about to come from the core, and whether it's the
    /// app's own choice, because the last one didn't come.
    pub fn chosen(&self, stream: &Stream, by_itself: bool) {
        lock_session(&self.session).chosen = Some((stream.clone(), by_itself));
    }

    fn cancel_background_tasks(&self) {
        let mut session = lock_session(&self.session);
        if let Some(task) = session.tidb_task.take() {
            task.abort();
        }
        if let Some(task) = session.recovery_task.take() {
            task.abort();
        }
        cancel_sleep_timer(&mut session);
        drop(session);
        if let Some(task) = lock_autohide_task(&self.autohide_task).take() {
            task.abort();
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RecoveryDisposition {
    Scheduled,
    InFlight,
    Exhausted,
    Unavailable,
}

fn schedule_automatic_recovery(
    state: &PlaybackState,
    session: &Arc<Mutex<SessionState>>,
    controller: &Arc<OnceLock<PlaybackController>>,
    ui: &slint::Weak<MainWindow>,
    runtime_handle: &tokio::runtime::Handle,
) -> RecoveryDisposition {
    let Some(controller) = controller.get().cloned() else {
        return RecoveryDisposition::Unavailable;
    };
    let (generation, url, start_at) = {
        let mut current = lock_session(session);
        if current
            .recovery_task
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return RecoveryDisposition::InFlight;
        }
        current.recovery_task = None;
        // One that didn't answer for so long, or that nobody picked: no second time.
        let hopeless = !current.came
            && (current.by_itself
                || current.load_requested_at.is_some_and(|asked| asked.elapsed() > LONG_WAIT));
        if hopeless || !current.recovery.claim_automatic_retry() {
            return RecoveryDisposition::Exhausted;
        }
        let Some(url) = current.url.clone() else {
            return RecoveryDisposition::Unavailable;
        };
        let start_at = goes_on_at(current.last_time, state.duration > 0.0);
        (current.playback_generation, url, start_at)
    };

    let task_session = session.clone();
    let task_ui = ui.clone();
    let task = runtime_handle.spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        // By now it's known what its server said, if it said anything.
        let refused = refused(&task_session);
        if refused == Some(TOO_MANY) {
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        // It may be the film's own link that's too old, or that wants to be asked for every time.
        let led_on = crate::film_link::led_on(&url);
        let no_use = refused.is_some_and(is_final) && !led_on;
        let mut opened = String::new();
        let current_source = {
            let mut current = lock_session(&task_session);
            let current_source = current.playback_generation == generation
                && current.url.as_deref() == Some(url.as_str());
            if current_source && !no_use {
                opened = crate::film_link::once_more(&url, current.came);
                current.opened = Some(opened.clone());
                current.load_requested_at = Some(Instant::now());
                current.begin_subtitle_reload();
            }
            current.recovery_task = None;
            current_source
        };
        if !current_source {
            tracing::debug!(generation, "discarded stale playback recovery callback");
            return;
        }
        if no_use {
            another_source(&task_ui, why_not("", refused), refused);
            return;
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = task_ui.upgrade() {
                ui.set_player_error("".into());
                // (The last picture is gone with the old connection: the waiting page, not black.)
                ui.set_player_has_video_frame(false);
                ui.set_player_loading(true);
                ui.set_player_status_message("Trying Again…".into());
            }
        });
        log_command(controller.send(PlaybackCommand::Load { url: opened, start_at }));
    });
    lock_session(session).recovery_task = Some(task);
    RecoveryDisposition::Scheduled
}

/// A source that took this long to say no would only take as long again.
const LONG_WAIT: Duration = Duration::from_secs(12);

/// Where a link that's opened once more goes on: a little before it broke off, or, when
/// nothing of it ever came, where it was to start.
/// When the sound was last turned up or down by hand.
static TURNED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// So long MPV may take to follow.
const FOLLOWS: std::time::Duration = std::time::Duration::from_millis(400);

fn being_turned() -> bool {
    TURNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some_and(|when| when.elapsed() < FOLLOWS)
}

/// Remembers how loud it is, once nobody has turned it for a while.
fn turned_to(volume: f32) {
    let now = std::time::Instant::now();
    let last = |now| *TURNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) == Some(now);
    *TURNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        // (Silence isn't kept: a film without sound next time would look broken.)
        if last(now) && volume > 0.0 {
            crate::config::change_config(|config| config.volume = volume);
        }
    });
}

fn goes_on_at(last_time: u64, was_on: bool) -> Option<f64> {
    let at = if was_on { last_time.saturating_sub(3) } else { last_time };
    (at > 0 && !crate::models::live::is_on()).then_some(at as f64)
}

/// "Too many requests": less asking is what helps.
const TOO_MANY: u16 = 429;

/// How the source's server said no just now, if it did: 404, 429.
fn refused(session: &Arc<Mutex<SessionState>>) -> Option<u16> {
    let asked = lock_session(session).load_requested_at?;
    // (Not what was said about the timeline's pictures, an hour ago.)
    let lately = Instant::now().checked_sub(Duration::from_secs(20));
    playback_mpv::refused_since(lately.map_or(asked, |lately| lately.max(asked)))
}

/// Whether a server that said this says it again. Too many requests, or trouble of its own,
/// can be over in a moment.
fn is_final(status: u16) -> bool {
    (400..500).contains(&status) && !matches!(status, 408 | 425 | TOO_MANY)
}

/// Why it doesn't play, in words: what the server said, or the player's own reasons.
fn why_not(error: &str, refused: Option<u16>) -> String {
    match refused {
        Some(status @ (401 | 403)) => {
            format!("The source refused to play ({status}). Its link may be too old.")
        }
        Some(status @ (404 | 410)) => format!("The file isn’t there any more ({status})."),
        Some(TOO_MANY) => {
            "Too many requests at once (429). It works again in a minute or two.".into()
        }
        Some(451) => "The file was taken down (451).".into(),
        Some(504) => "The source didn’t answer in time.".into(),
        Some(status @ 500..) => format!("The source’s server has a problem ({status})."),
        Some(status) => format!("The source said no ({status})."),
        None if error.contains("(-13)") => "The source can’t be reached right now.".into(),
        None if error.contains("(-14)") => {
            "The sound couldn’t be started.\nCheck your speakers or headphones.".into()
        }
        None if error.contains("(-16)") || error.contains("(-17)") => {
            "This isn’t a file that can be played.".into()
        }
        None => "The source stopped working.".into(),
    }
}

/// The add-on that the source that's on is from. For the log.
fn playing_from(core: &Arc<Runtime<DesktopEnv, AppModel>>) -> String {
    core.model()
        .ok()
        .and_then(|model| {
            Some(crate::next_source::addon_of(&model.player.selected.as_ref()?.stream))
        })
        .unwrap_or_default()
}

/// The next source, or these words when there's none to go on with.
fn another_source(ui: &slint::Weak<MainWindow>, why: String, refused: Option<u16>) {
    let _ = ui.upgrade_in_event_loop(move |ui| {
        ui.invoke_player_source_failed(why.into(), refused == Some(TOO_MANY));
    });
}

/// Why a file came to its end.
#[derive(Debug, Eq, PartialEq)]
enum Ending {
    Over,
    /// It is shorter than where the film was left: this link, from its start.
    PastTheEnd(String),
    /// The connection broke, somewhere in the middle.
    CutOff,
    /// It wasn't the film, only an add-on's few words about it.
    Message,
}

fn how_it_ended(
    state: &PlaybackState,
    session: &Arc<Mutex<SessionState>>,
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
) -> Ending {
    let film_length = core
        .model()
        .ok()
        .map(|model| film_length(&model))
        .unwrap_or_default();
    let mut current = lock_session(session);
    let at = current.last_time as f64;
    if state.duration > 0.0 && at > state.duration + 2.0 {
        current.last_time = 0;
        if let Some(url) = current.opened.clone() {
            return Ending::PastTheEnd(url);
        }
    }
    // (What was downloaded is what it is, and doesn't break off.)
    let here = current.opened.as_deref().is_some_and(|link| link.starts_with("file:") || !link.contains("://"));
    if here {
        Ending::Over
    } else if position::is_a_message(state.duration, film_length) {
        Ending::Message
    } else if position::was_over(at, state.duration) {
        Ending::Over
    } else {
        Ending::CutOff
    }
}

fn consume_end_sleep_timer(session: &Arc<Mutex<SessionState>>) -> bool {
    let mut current = lock_session(session);
    let should_stop = current
        .sleep_timer
        .as_mut()
        .is_some_and(crate::player_features::SleepTimerState::consume_episode_end);
    if should_stop {
        cancel_sleep_timer(&mut current);
    } else if current.sleep_timer.as_ref().is_some_and(|timer| {
        matches!(
            timer.mode,
            crate::player_features::SleepMode::EndOfCurrent
                | crate::player_features::SleepMode::EndOfNext
        )
    }) {
        current.preserve_end_timer_for_next_load = true;
    }
    should_stop
}

fn queue_player_status(ui: &slint::Weak<MainWindow>, message: impl Into<SharedString>) {
    let message = message.into();
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            ui.set_player_status_message(message);
        }
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal event dispatcher wiring independent subsystem handles; grouping them into a struct would add indirection without reuse"
)]
fn handle_event(
    event: PlaybackEvent,
    state_slot: &SharedPlaybackState,
    session: &Arc<Mutex<SessionState>>,
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
    controller: &Arc<OnceLock<PlaybackController>>,
    ui: &slint::Weak<MainWindow>,
    ui_state_scheduler: &Arc<UiStateScheduler>,
    discord_rpc: &Arc<crate::discord::DiscordRpc>,
    media_session: &Arc<crate::media_session::MediaSession>,
    autohide_task: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: &tokio::runtime::Handle,
    shader_coordinator: &SharedShaderCoordinator,
    thumbnails: &crate::thumbnail_preview::ThumbnailPreview,
) {
    match event {
        PlaybackEvent::State(state) => {
            let previous = read_state(state_slot).clone();
            if previous.loading != state.loading
                || previous.loaded != state.loaded
                || previous.paused != state.paused
                || previous.buffering != state.buffering
                || previous.seeking != state.seeking
            {
                tracing::info!(
                    loading = state.loading,
                    loaded = state.loaded,
                    paused = state.paused,
                    buffering = state.buffering,
                    seeking = state.seeking,
                    duration_seconds = state.duration,
                    "MPV playback state changed"
                );
            }
            match state_slot.write() {
                Ok(mut current) => *current = state.clone(),
                Err(poisoned) => *poisoned.into_inner() = state.clone(),
            }
            let begun = {
                let mut session = lock_session(session);
                // (Not by the last words about the one before it.)
                let of_this_one = state.loaded
                    && state.started.is_some_and(|started| {
                        session.load_requested_at.is_some_and(|asked| started > asked)
                    });
                let begun = of_this_one && !session.came;
                session.came |= of_this_one;
                begun
            };
            if begun {
                tracing::info!(from = playing_from(core), "a source came");
            }
            lock_session(session).recovery.observe_playback(
                state.loaded,
                state.paused,
                state.buffering,
                Instant::now(),
            );
            dispatch_state_to_core(
                &state,
                session,
                core,
                discord_rpc,
                media_session,
                ui,
                runtime_handle,
            );
            schedule_ui_state(
                ui,
                state_slot,
                ui_state_scheduler,
                autohide_task,
                runtime_handle,
            );
        }
        PlaybackEvent::FileLoaded => {
            let (load_elapsed_ms, thumbnail_source, pause_restore, pending_subtitles) = {
                let mut session = lock_session(session);
                (
                    session
                        .load_requested_at
                        .map(|started_at| started_at.elapsed().as_millis()),
                    session.opened.as_ref().map(|url| ThumbnailSource {
                        generation: session.playback_generation,
                        url: url.clone(),
                        initial_position: session.last_time as f64,
                        wait: playback_mpv::is_remote(url),
                    }),
                    session.pending_pause_restore.take(),
                    session.on_file_loaded(),
                )
            };
            tracing::info!(?load_elapsed_ms, "MPV file loaded");
            if let Some(source) = thumbnail_source {
                let (generation, wait) = (source.generation, source.wait);
                // Reading where its pictures are takes a few small questions. More of them, or
                // a second player for a film without such a list, only once the film itself
                // has filled its buffer.
                thumbnails.prewarm(source);
                if wait {
                    let thumbnails = thumbnails.clone();
                    runtime_handle.spawn(async move {
                        tokio::time::sleep(REMOTE_THUMBNAIL_DELAY).await;
                        thumbnails.settled(generation);
                    });
                }
            }
            restore_stream_state(core, controller, ui, &read_state(state_slot).clone());
            if let Some(controller) = controller.get() {
                send_external_subtitles(controller, pending_subtitles, ui);
            }
            if let (Some(controller), Some(paused)) = (controller.get(), pause_restore) {
                log_command(controller.send(PlaybackCommand::SetPaused(paused)));
            }
            // Binge/autoplay advances episodes with no user interaction, so the
            // UI-side activity hooks never fire to reclaim keyboard focus. Anchor
            // it here: every started file routes through FileLoaded.
            {
                let ui = ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.invoke_focus_app_shortcuts();
                    }
                });
            }
        }
        PlaybackEvent::Ended { reason, error } => {
            tracing::info!(?reason, error = error.as_deref(), "MPV playback ended");
            // (A start at the very end: there's nothing left to play, which MPV calls an error.)
            let nothing_left = reason == EndReason::Error
                && read_state(state_slot).duration > 0.0
                && error.as_deref().is_some_and(|error| error.contains("(-16)"));
            // A channel has no end: when the line drops, it is called again, or its next source is.
            if reason == EndReason::Eof && crate::models::live::is_on() {
                let lasted = crate::models::live::lasted();
                let url = lock_session(session).opened.clone();
                let controller = controller.clone();
                let ui = ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = ui.upgrade() else { return };
                    let alone = slint::Model::row_count(&ui.get_stream_links()) < 2;
                    if crate::models::live::once_more(lasted, alone)
                        && let (Some(controller), Some(url)) = (controller.get(), url)
                    {
                        tracing::info!("the channel stopped sending: once more");
                        log_command(controller.send(PlaybackCommand::Load { url, start_at: None }));
                    } else if ui.get_live_corner() {
                        ui.invoke_player_close();
                    } else {
                        tracing::info!("the channel stopped sending again: its next source");
                        crate::models::live::starts_anew();
                        ui.invoke_player_source_failed("The channel stopped sending.".into(), false);
                    }
                });
                return;
            }
            if reason == EndReason::Eof || nothing_left {
                let state = read_state(state_slot).clone();
                let more = core.model().ok().is_some_and(|model| {
                    model.ctx.profile.settings.binge_watching && model.player.next_video.is_some()
                });
                let from_the_start = lock_session(session).last_time == 0;
                match how_it_ended(&state, session, core) {
                    Ending::Over if nothing_left && from_the_start => {
                        let refused = refused(session);
                        return another_source(ui, why_not("(-16)", refused), refused);
                    }
                    // Seen to the end last time, and nothing comes after it: once more, then.
                    Ending::Over if nothing_left && !more => {
                        let url = {
                            let mut current = lock_session(session);
                            current.last_time = 0;
                            current.opened.clone()
                        };
                        if let (Some(controller), Some(url)) = (controller.get(), url) {
                            log_command(
                                controller.send(PlaybackCommand::Load { url, start_at: None }),
                            );
                        }
                        return;
                    }
                    Ending::Over => {}
                    Ending::PastTheEnd(url) => {
                        tracing::info!("the file is shorter than where the film was left; from its start");
                        if let Some(controller) = controller.get() {
                            log_command(controller.send(PlaybackCommand::Load {
                                url,
                                start_at: None,
                            }));
                        }
                        return;
                    }
                    Ending::CutOff => {
                        tracing::warn!(
                            duration_seconds = state.duration,
                            "the source stopped before the film's end; going on from there"
                        );
                        if matches!(
                            schedule_automatic_recovery(&state, session, controller, ui, runtime_handle),
                            RecoveryDisposition::Exhausted | RecoveryDisposition::Unavailable
                        ) {
                            another_source(
                                ui,
                                "The source stopped before the end.".to_owned(),
                                None,
                            );
                        }
                        return;
                    }
                    Ending::Message => {
                        another_source(
                            ui,
                            "The add-on sent a short message instead of the film.".to_owned(),
                            None,
                        );
                        return;
                    }
                }
                dispatch_player(core, ActionPlayer::Ended);
                if consume_end_sleep_timer(session) {
                    if let Some(controller) = controller.get() {
                        log_command(controller.send(PlaybackCommand::SetPaused(true)));
                    }
                    queue_player_status(ui, "Sleep timer finished at the episode boundary");
                    let ui = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui.upgrade() {
                            ui.set_player_sleep_timer_label("".into());
                            if ui.get_player_pip_active() {
                                ui.invoke_player_toggle_pip();
                            }
                        }
                    });
                    return;
                }
                let playing = core.model().ok().and_then(|model| {
                    let meta = model.player.meta_item.as_ref()?.content.as_ref().and_then(Loadable::ready)?.preview.id.clone();
                    let video = model.player.selected.as_ref()?.stream_request.as_ref().map(|request| request.path.id.clone());
                    Some((meta, video))
                });
                if playing.is_some_and(|(meta, video)| crate::playlists::goes_on(&meta, video.as_deref())) {
                    let ui = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = ui.upgrade() else { return };
                        if ui.get_player_pip_active() {
                            ui.invoke_player_toggle_pip();
                        }
                        ui.global::<crate::Lists>().invoke_go_on();
                    });
                    return;
                }
                let ask = more && crate::config::load_config().ask_still_watching && crate::player_habits::went_on();
                let advanced = more && play_next(core);
                if advanced {
                    if ask {
                        tracing::info!("nobody touched anything for a few episodes: asking");
                        lock_session(session).pending_pause_restore = Some(true);
                    }
                    let ui = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui.upgrade() {
                            ui.set_player_active_episode_idx(
                                ui.get_player_active_episode_idx() + 1,
                            );
                            ui.set_player_still_watching(ask);
                        }
                    });
                } else {
                    // No black page after the credits: on to the next episode's
                    // sources, or back to the title's page.
                    let ui = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = ui.upgrade() else { return };
                        if ui.get_player_pip_active() {
                            ui.invoke_player_toggle_pip();
                        }
                        if more {
                            ui.invoke_player_next_episode();
                        } else if ui.get_show_player() || ui.get_live_corner() {
                            ui.invoke_player_close();
                            // (What is over doesn't go on in the corner.)
                            if ui.get_live_corner() {
                                ui.invoke_player_close();
                            }
                        }
                    });
                }
            } else if reason == EndReason::Stopped {
                // Closed or swapped for another source: nothing went wrong.
            } else {
                match schedule_automatic_recovery(
                    &read_state(state_slot),
                    session,
                    controller,
                    ui,
                    runtime_handle,
                ) {
                    RecoveryDisposition::Scheduled | RecoveryDisposition::InFlight => {}
                    RecoveryDisposition::Exhausted | RecoveryDisposition::Unavailable => {
                        let refused = refused(session);
                        let why = why_not(error.as_deref().unwrap_or_default(), refused);
                        another_source(ui, why, refused);
                        let ui = ui.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui.upgrade().filter(|ui| ui.get_live_corner()) {
                                ui.invoke_player_close();
                            }
                        });
                    }
                }
            }
        }
        PlaybackEvent::FrameCaptured { request_id, path } => {
            tracing::info!(request_id, path = %path.display(), "frame captured");
            lock_session(session).last_capture_path = Some(path.clone());
            let ui = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui.upgrade() {
                    ui.set_player_last_capture_path(path.to_string_lossy().into_owned().into());
                    ui.set_player_status_message("Frame captured".into());
                }
            });
        }
        PlaybackEvent::FrameCaptureFailed {
            request_id,
            path,
            message,
        } => {
            tracing::error!(request_id, path = %path.display(), %message, "frame capture failed");
            queue_player_status(ui, format!("Frame capture failed: {message}"));
        }
        PlaybackEvent::ChaptersUpdated(chapters) => {
            tracing::debug!(chapter_count = chapters.len(), "embedded chapters updated");
            let duration = read_state(state_slot).duration;
            // (One chapter is the whole film.)
            let rows = if chapters.len() > 1 {
                chapters
                    .iter()
                    .map(|chapter| ChapterRow {
                        title: chapter.title.clone(),
                        seconds: chapter.start,
                        part: if duration > 0.0 { (chapter.start / duration) as f32 } else { 0.0 },
                    })
                    .collect()
            } else {
                Vec::new()
            };
            show_chapters(ui, rows);
        }
        PlaybackEvent::HdrStateChanged {
            requested,
            applied,
            content_hdr,
            passthrough_available,
        } => {
            tracing::info!(
                ?requested,
                ?applied,
                content_hdr,
                passthrough_available,
                "HDR state changed"
            );
            let ui = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui.upgrade() {
                    ui.set_player_hdr_mode(hdr_mode_index(applied));
                    ui.set_player_hdr_content(content_hdr);
                    ui.set_player_hdr_passthrough_available(passthrough_available);
                    if requested == HdrMode::Passthrough && applied != requested {
                        ui.set_player_status_message(
                            "HDR passthrough is unavailable; tone mapping is active".into(),
                        );
                    }
                }
            });
        }
        PlaybackEvent::SpatialAudioChanged {
            requested,
            applied,
            message,
        } => {
            tracing::info!(?requested, ?applied, %message, "spatial audio state changed");
            let fallback = requested != applied;
            let ui = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui.upgrade() {
                    ui.set_settings_spatial_audio_status(message.clone().into());
                    if fallback {
                        ui.set_player_status_message(message.into());
                    }
                }
            });
        }
        PlaybackEvent::ClientMessage(args) => {
            tracing::debug!(argument_count = args.len(), "MPV client message received");
        }
        PlaybackEvent::VideoShadersConfigured { request_id } => {
            let update = {
                let mut coordinator = lock_shader_coordinator(shader_coordinator);
                coordinator.configured(request_id)
            };
            if let (Some(controller), Some(update)) = (controller.get(), update) {
                tracing::info!(
                    request_id,
                    effective_preset = ?update.projection.active_preset,
                    "MPV video shaders configured"
                );
                dispatch_shader_update(controller, ui, update);
            } else {
                tracing::debug!(request_id, "ignored stale video shader acknowledgement");
            }
        }
        PlaybackEvent::VideoShadersRejected {
            request_id,
            message,
        } => {
            let update = {
                let mut coordinator = lock_shader_coordinator(shader_coordinator);
                coordinator.rejected(request_id, message.clone())
            };
            if let (Some(controller), Some(update)) = (controller.get(), update) {
                tracing::warn!(request_id, %message, "MPV rejected video shader configuration");
                dispatch_shader_update(controller, ui, update);
            } else {
                tracing::debug!(request_id, "ignored stale video shader rejection");
            }
        }
        PlaybackEvent::Warning(error) => tracing::warn!(%error, "MPV command failed"),
        PlaybackEvent::Error(error) => {
            tracing::error!(%error, "MPV playback error");
            match schedule_automatic_recovery(
                &read_state(state_slot),
                session,
                controller,
                ui,
                runtime_handle,
            ) {
                RecoveryDisposition::Scheduled | RecoveryDisposition::InFlight => {}
                RecoveryDisposition::Exhausted | RecoveryDisposition::Unavailable => {
                    show_player_error(ui, why_not(&error, None));
                }
            }
        }
        PlaybackEvent::Shutdown => tracing::info!("MPV playback shutdown event received"),
    }
}

fn hdr_mode_index(mode: HdrMode) -> i32 {
    match mode {
        HdrMode::Auto => 0,
        HdrMode::Passthrough => 1,
        HdrMode::ToneMap => 2,
        HdrMode::Disabled => 3,
    }
}

struct TidbRequest {
    video_key: String,
    id_type: &'static str,
    media_id: String,
    season: Option<u32>,
    episode: Option<u32>,
    duration_secs: i64,
}

struct DiscordMedia {
    title: String,
    image: Option<String>,
    /// Next-best cover candidate (e.g. the background) used only by the OS media
    /// session, so a broken poster URL still yields a thumbnail. Discord fetches
    /// `image` remotely itself and does not use this.
    image_fallback: Option<String>,
    /// The same in its parts, for Discord.
    show: String,
    place: Option<String>,
    episode: Option<String>,
    link: Option<String>,
}

/// How long what's playing should be, in seconds; 0 when nobody knows.
fn film_length(model: &AppModel) -> f64 {
    let playing = selected_player_video_id(&model.player);
    let before = model
        .player
        .library_item
        .as_ref()
        .filter(|item| item.state.video_id.as_deref() == Some(playing.as_str()))
        .map(|item| position::of_item(item.state.time_offset, item.state.duration).1)
        .filter(|length| *length > 0.0);
    before.unwrap_or_else(|| {
        model
            .player
            .meta_item
            .as_ref()
            .and_then(|resource| resource.content.as_ref().and_then(Loadable::ready))
            .and_then(|meta_item| meta_item.preview.runtime.as_deref())
            .map_or(0.0, crate::how_long::of_runtime)
    })
}

struct CorePlaybackProjection {
    discord_enabled: bool,
    /// How long the film should be, in seconds; 0 when nobody knows.
    film_length: f64,
    /// The library's place in it is one of this program's old ones (`position`).
    old_place: bool,
    media: Option<DiscordMedia>,
    tidb_request: Option<TidbRequest>,
    resolved_video_hash: Option<Option<String>>,
}

#[cfg_attr(feature = "profiling", hotpath::measure)]
fn project_core_playback_state(
    model: &AppModel,
    duration_secs: i64,
    needs_media_meta: bool,
    needs_discord_media: bool,
    needs_tidb_request: bool,
    needs_video_hash: bool,
) -> CorePlaybackProjection {
    let discord_enabled = model.ctx.profile.settings.discord_rpc_enabled;
    let meta_item = model
        .player
        .meta_item
        .as_ref()
        .and_then(|meta_item| meta_item.content.as_ref().and_then(Loadable::ready));

    let tidb_request = if needs_tidb_request {
        meta_item.map(|meta_item| {
            let season = model
                .player
                .series_info
                .as_ref()
                .map(|series| series.season);
            let episode = model
                .player
                .series_info
                .as_ref()
                .map(|series| series.episode);
            let source_id = meta_item.preview.id.as_str();
            let (id_type, media_id) = if source_id.starts_with("tt") {
                ("imdb_id", source_id.to_owned())
            } else if let Some(stripped) = source_id.strip_prefix("tmdb:") {
                ("tmdb_id", stripped.to_owned())
            } else {
                ("tmdb_id", source_id.to_owned())
            };
            TidbRequest {
                video_key: format!(
                    "{}:{}:{}:{duration_secs}",
                    source_id,
                    season.unwrap_or_default(),
                    episode.unwrap_or_default()
                ),
                id_type,
                media_id,
                season,
                episode,
                duration_secs,
            }
        })
    } else {
        None
    };

    // Built for the OS media session whenever its metadata is stale, and for
    // Discord on its own cadence. Gating the Discord case on `discord_enabled`
    // here keeps this off the hot path when Discord is disabled.
    let media = (needs_media_meta || (needs_discord_media && discord_enabled)).then(|| {
        let title = model
            .player
            .selected
            .as_ref()
            .and_then(|selected| {
                meta_item
                    .zip(selected.stream_request.as_ref())
                    .map(|(meta_item, stream_request)| {
                        match meta_item
                            .videos
                            .iter()
                            .find(|video| video.id == stream_request.path.id)
                        {
                            Some(video)
                                if meta_item.preview.behavior_hints.default_video_id.is_none() =>
                            {
                                match &video.series_info {
                                    Some(series_info) => format!(
                                        "{} - {} ({}x{})",
                                        meta_item.preview.name,
                                        video.title,
                                        series_info.season,
                                        series_info.episode
                                    ),
                                    None => format!("{} - {}", meta_item.preview.name, video.title),
                                }
                            }
                            _ => meta_item.preview.name.to_owned(),
                        }
                    })
                    .or_else(|| selected.stream.name.to_owned())
            })
            .unwrap_or_else(|| "Unknown".to_owned());
        // Ordered cover candidates: poster first, then background, then the
        // library poster. `image` is the primary; the OS media session falls
        // through to the next when an earlier URL cannot be fetched or decoded.
        let library_poster = model
            .player
            .selected
            .as_ref()
            .and_then(|selected| selected.stream_request.as_ref())
            .and_then(|req| model.ctx.library.items.get(&req.path.id))
            .and_then(|lib_item| lib_item.poster.as_ref().map(ToString::to_string));
        let mut candidates: Vec<String> = Vec::new();
        for candidate in [
            meta_item
                .and_then(|meta_item| meta_item.preview.poster.as_ref().map(ToString::to_string)),
            meta_item.and_then(|meta_item| {
                meta_item
                    .preview
                    .background
                    .as_ref()
                    .map(ToString::to_string)
            }),
            library_poster,
        ]
        .into_iter()
        .flatten()
        {
            if !candidate.is_empty() && !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
        let stream_id = model
            .player
            .selected
            .as_ref()
            .and_then(|selected| selected.stream_request.as_ref())
            .map(|request| request.path.id.as_str());
        let video = meta_item
            .filter(|meta_item| meta_item.preview.behavior_hints.default_video_id.is_none())
            .and_then(|meta_item| {
                meta_item
                    .videos
                    .iter()
                    .find(|video| Some(video.id.as_str()) == stream_id)
            });
        let imdb = [meta_item.map(|meta_item| meta_item.preview.id.as_str()), stream_id]
            .into_iter()
            .flatten()
            .filter_map(|id| id.split(':').next())
            .find(|id| {
                id.strip_prefix("tt")
                    .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            });
        DiscordMedia {
            show: meta_item.map_or_else(|| title.clone(), |meta_item| meta_item.preview.name.clone()),
            place: video.and_then(|video| video.series_info.as_ref()).map(|info| {
                if info.season == 0 {
                    format!("Special {}", info.episode)
                } else {
                    format!("Season {}, Episode {}", info.season, info.episode)
                }
            }),
            episode: video.map(|video| video.title.clone()),
            link: imdb.map(|id| format!("https://www.imdb.com/title/{id}/")),
            title,
            image: candidates.first().cloned(),
            image_fallback: candidates.get(1).cloned(),
        }
    });

    let resolved_video_hash = needs_video_hash
        .then(|| {
            model
                .player
                .stream
                .as_ref()
                .and_then(Loadable::ready)
                .map(|(_, stream)| stream.behavior_hints.video_hash.clone())
        })
        .flatten();

    CorePlaybackProjection {
        film_length: film_length(model),
        old_place: model
            .player
            .library_item
            .as_ref()
            .is_some_and(|item| position::is_old(item.state.duration)),
        discord_enabled,
        media,
        tidb_request,
        resolved_video_hash,
    }
}

fn dispatch_state_to_core(
    state: &PlaybackState,
    session: &Arc<Mutex<SessionState>>,
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
    discord_rpc: &Arc<crate::discord::DiscordRpc>,
    media_session: &Arc<crate::media_session::MediaSession>,
    ui: &slint::Weak<MainWindow>,
    runtime_handle: &tokio::runtime::Handle,
) {
    let now = Instant::now();
    let current_time_secs = state.time.round().max(0.0) as i64;
    let duration_secs = state.duration.round().max(0.0) as i64;
    let (needs_tidb_request, needs_discord_media, needs_media_meta, needs_video_hash) = {
        let current = lock_session(session);
        (
            state.loaded && duration_secs > 0 && current.tidb_fetched_id.is_none(),
            state.loaded
                && (current
                    .last_discord_projection_at
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(5))
                    || current.last_discord_paused != Some(state.paused)),
            state.loaded,
            !current.video_hash_resolved,
        )
    };

    let core_projection = core.model().ok().map(|model| {
        project_core_playback_state(
            &model,
            duration_secs,
            needs_media_meta,
            needs_discord_media,
            needs_tidb_request,
            needs_video_hash,
        )
    });

    if let Some(request) = core_projection
        .as_ref()
        .and_then(|projection| projection.tidb_request.as_ref())
    {
        let fetch_generation = {
            let mut current = lock_session(session);
            if current.tidb_fetched_id.is_some() {
                None
            } else {
                if let Some(task) = current.tidb_task.take() {
                    task.abort();
                }
                current.tidb_fetched_id = Some(request.video_key.clone());
                current.tidb_segments.clear();
                Some(current.playback_generation)
            }
        };
        if let Some(fetch_generation) = fetch_generation {
            let expected_id = request.video_key.clone();
            let session_clone = session.clone();
            let fetch_task = crate::theintrodb::fetch_segments(
                runtime_handle,
                crate::secure_settings::tidb_api_key(),
                request.id_type,
                request.media_id.clone(),
                request.season,
                request.episode,
                request.duration_secs,
                move |segments| {
                    let mut current = lock_session(&session_clone);
                    if current.playback_generation != fetch_generation
                        || current.tidb_fetched_id.as_deref() != Some(expected_id.as_str())
                    {
                        tracing::debug!("ignored stale TheIntroDB response");
                        return;
                    }
                    current.tidb_segments = segments;
                    current.tidb_task = None;
                },
            );
            let mut current = lock_session(session);
            if current.playback_generation == fetch_generation
                && current.tidb_fetched_id.as_deref() == Some(request.video_key.as_str())
            {
                current.tidb_task = Some(fetch_task);
            } else {
                fetch_task.abort();
            }
        }
    }

    let discord_enabled = core_projection
        .as_ref()
        .map(|projection| projection.discord_enabled)
        .unwrap_or_else(|| lock_session(session).last_discord_enabled.unwrap_or(false));
    let discord_connection_change = {
        let mut current = lock_session(session);
        if current.last_discord_enabled == Some(discord_enabled) {
            None
        } else {
            current.last_discord_enabled = Some(discord_enabled);
            if !discord_enabled {
                current.last_discord_activity = None;
                current.last_discord_projection_at = None;
                current.last_discord_paused = None;
            }
            Some(discord_enabled)
        }
    };
    match discord_connection_change {
        Some(true) => {
            let _ = discord_rpc.connect();
        }
        Some(false) => {
            let _ = discord_rpc.disconnect();
        }
        None => {}
    }

    if discord_enabled && state.loaded {
        if let Some(media) = core_projection
            .as_ref()
            .and_then(|projection| projection.media.as_ref())
        {
            let (start_timestamp, end_timestamp) = if state.paused {
                (None, None)
            } else {
                let now_unix = chrono::Utc::now().timestamp();
                (
                    Some(now_unix - current_time_secs),
                    (duration_secs > 0).then_some(now_unix + (duration_secs - current_time_secs)),
                )
            };
            let activity = crate::discord::Watching {
                title: media.show.clone(),
                place: media.place.clone(),
                episode: media.episode.clone(),
                image: media.image.clone(),
                link: media.link.clone(),
                paused: state.paused,
                start_timestamp,
                end_timestamp,
            };
            let activity_changed = {
                let mut current = lock_session(session);
                current.last_discord_projection_at = Some(now);
                current.last_discord_paused = Some(state.paused);
                let changed = current.last_discord_activity.as_ref() != Some(&activity);
                if changed {
                    current.last_discord_activity = Some(activity.clone());
                }
                changed
            };
            if activity_changed {
                let _ = discord_rpc.set_activity(activity);
            }
        }
    } else if !state.loaded {
        let should_clear = {
            let mut current = lock_session(session);
            let changed = current.last_discord_activity.take().is_some();
            current.last_discord_projection_at = None;
            current.last_discord_paused = None;
            changed
        };
        if should_clear {
            let _ = discord_rpc.clear_activity();
        }
    }

    // OS media session (system controls + wake lock). Independent of Discord:
    // reflects playback whether or not Discord presence is enabled.
    if state.loaded {
        if let Some(media) = core_projection
            .as_ref()
            .and_then(|projection| projection.media.as_ref())
        {
            let should_update = {
                let mut current = lock_session(session);
                let key = (
                    current.playback_generation,
                    duration_secs,
                    media.title.clone(),
                    media.image.clone(),
                );
                if current.last_media_meta_key.as_ref() != Some(&key) {
                    current.last_media_meta_key = Some(key);
                    true
                } else {
                    false
                }
            };
            if should_update {
                media_session.set_metadata(
                    &media.title,
                    media.image.as_deref(),
                    media.image_fallback.as_deref(),
                    duration_secs,
                );
            }
        }

        let playing = !state.paused;
        let push_playback = {
            let mut current = lock_session(session);
            let changed = current.last_media_playing != Some(playing)
                || current
                    .last_media_push_at
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1));
            if changed {
                current.last_media_playing = Some(playing);
                current.last_media_push_at = Some(now);
            }
            changed
        };
        if push_playback {
            media_session.set_playback(playing, current_time_secs);
            crate::taskbar_media::set_state(if playing {
                crate::taskbar_media::ButtonState::Playing
            } else {
                crate::taskbar_media::ButtonState::Paused
            });
            crate::taskbar_media::set_progress(current_time_secs, duration_secs);
        }
    } else {
        let should_clear = {
            let mut current = lock_session(session);
            let changed = current.last_media_meta_key.take().is_some()
                || current.last_media_playing.take().is_some();
            current.last_media_push_at = None;
            changed
        };
        if should_clear {
            media_session.clear();
            crate::taskbar_media::set_state(crate::taskbar_media::ButtonState::Hidden);
        }
    }

    let mut paused_action = None;
    let mut time_action = None;
    let mut video_params_action = None;
    let skip_button_state;
    {
        let mut current = lock_session(session);
        if let Some(resolved_hash) = core_projection
            .as_ref()
            .and_then(|projection| projection.resolved_video_hash.as_ref())
        {
            current.video_hash_resolved = true;
            current.cached_video_hash = resolved_hash.clone();
        }

        if current.last_paused != Some(state.paused) {
            current.last_paused = Some(state.paused);
            paused_action = Some(ActionPlayer::PausedChanged {
                paused: state.paused,
            });
        }

        let time = current_time_secs.max(0) as u64;
        if state.loaded
            && !state.seeking
            && time >= current.last_time
            && current
                .last_time_dispatch
                .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            current.last_time = time;
            current.last_time_dispatch = Some(now);
            let (time, duration) =
                (position::for_core(state.time), position::for_core(state.duration));
            let device = PLAYER_DEVICE.to_owned();
            // From an old place it is a jump, not half an hour watched in a second.
            time_action = Some(
                if core_projection.as_ref().is_some_and(|projection| projection.old_place) {
                    ActionPlayer::Seek { time, duration, device }
                } else {
                    ActionPlayer::TimeChanged { time, duration, device }
                },
            );
        }

        let params_changed = current.last_video_params.as_ref().is_none_or(|previous| {
            previous.hash.as_deref() != current.cached_video_hash.as_deref()
                || previous.size != state.file_size
                || previous.filename.as_deref() != state.filename.as_deref()
        });
        if params_changed
            && (current.cached_video_hash.is_some()
                || state.file_size.is_some()
                || state.filename.is_some())
        {
            let params = VideoParams {
                hash: current.cached_video_hash.clone(),
                size: state.file_size,
                filename: state.filename.clone(),
            };
            current.last_video_params = Some(params.clone());
            video_params_action = Some(ActionPlayer::VideoParamsChanged {
                video_params: Some(params),
            });
        }

        let next_skip_button_state = if state.loaded {
            crate::theintrodb::check_active_segment(state.time, &current.tidb_segments)
                .map(|segment| {
                    crate::config::with_config(|config| match segment.segment_type.as_str() {
                        "intro" if config.tidb_show_intro => SkipButtonState::Intro,
                        "recap" if config.tidb_show_recap => SkipButtonState::Recap,
                        "credits" if config.tidb_show_credits => SkipButtonState::Credits,
                        "preview" if config.tidb_show_preview => SkipButtonState::Preview,
                        _ => SkipButtonState::Hidden,
                    })
                })
                .unwrap_or_else(|| {
                    embedded_chapter_skip(state)
                        .map(|(kind, _)| kind)
                        .unwrap_or(SkipButtonState::Hidden)
                })
        } else {
            SkipButtonState::Hidden
        };
        skip_button_state = (current.last_skip_button_state != Some(next_skip_button_state))
            .then_some(next_skip_button_state);
        if skip_button_state.is_some() {
            current.last_skip_button_state = Some(next_skip_button_state);
        }
    }

    if let Some(action) = paused_action {
        dispatch_player(core, action);
    }
    if state.loaded
        && let Some(projection) = &core_projection
    {
        let a_message = position::is_a_message(state.duration, projection.film_length);
        lock_session(session).a_message = a_message;
        if a_message {
            time_action = None;
        }
    }
    if let Some(action) = time_action {
        dispatch_player(core, action);
    }
    if let Some(action) = video_params_action {
        dispatch_player(core, action);
    }
    if let Some(skip_button_state) = skip_button_state {
        let ui = ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_player_show_skip_button(skip_button_state.is_visible());
                ui.set_player_skip_button_label(skip_button_state.label().into());
            }
        });
    }
}

/// The time of day, and when this is over at this speed.
pub(crate) fn say_times(ui: &MainWindow, left: f64, speed: f64) {
    let now = chrono::Local::now();
    ui.set_player_clock(now.format("%H:%M").to_string().into());
    let ends = (left.is_finite() && left > 0.0 && left < 86_400.0)
        .then(|| now + chrono::Duration::seconds((left / speed.max(0.1)) as i64))
        .map(|end| end.format("%H:%M").to_string())
        .unwrap_or_default();
    ui.set_player_ends(ends.into());
}

fn expand_language_code(code: &str) -> String {
    let code_lower = code.to_lowercase();
    match code_lower.as_str() {
        "eng" | "en" | "english" => "eng,en,english".to_string(),
        "fre" | "fra" | "fr" | "french" => "fre,fra,fr,french".to_string(),
        "ger" | "deu" | "de" | "german" => "ger,deu,de,german".to_string(),
        "spa" | "es" | "spanish" => "spa,es,spanish".to_string(),
        "ita" | "it" | "italian" => "ita,it,italian".to_string(),
        "por" | "pt" | "portuguese" => "por,pt,portuguese".to_string(),
        "rus" | "ru" | "russian" => "rus,ru,russian".to_string(),
        "zho" | "chi" | "zh" | "chinese" => "zho,chi,zh,chinese".to_string(),
        "hin" | "hi" | "hindi" => "hin,hi,hindi".to_string(),
        "mal" | "ml" | "malayalam" => "mal,ml,malayalam".to_string(),
        "tam" | "ta" | "tamil" => "tam,ta,tamil".to_string(),
        "tel" | "te" | "telugu" => "tel,te,telugu".to_string(),
        "jpn" | "ja" | "japanese" => "jpn,ja,japanese".to_string(),
        "kor" | "ko" | "korean" => "kor,ko,korean".to_string(),
        other => {
            if other.len() == 3 {
                format!("{other},{}", &other[..2])
            } else {
                other.to_string()
            }
        }
    }
}

/// What Settings say about the subtitles' looks, in the player's words.
fn subtitle_style(settings: &stremio_core::types::profile::Settings) -> SubtitleStyle {
    let color = |hex: &str, usual: slint::Color| {
        let color = crate::config::parse_color(hex).unwrap_or(usual);
        [color.alpha(), color.red(), color.green(), color.blue()]
    };
    let black = slint::Color::from_rgb_u8(0, 0, 0);
    SubtitleStyle {
        font: match settings.subtitles_font.as_str() {
            crate::models::settings::STREMIOS_FONT => "SF Pro Text",
            "PlusJakartaSans" => "Plus Jakarta Sans",
            "Courier" => "Courier New",
            font => font,
        }
        .to_owned(),
        bold: settings.subtitles_bold,
        color: color(&settings.subtitles_text_color, slint::Color::from_rgb_u8(255, 255, 255)),
        background: color(&settings.subtitles_background_color, slint::Color::default()),
        outline: color(&settings.subtitles_outline_color, black),
        over_their_own: settings.ass_subtitles_styling,
    }
}

/// The subtitles lie at the height that was chosen, but over the player's buttons while those
/// are out.
fn place_subtitles(ui: &MainWindow, controller: &PlaybackController) {
    let from_below = ui
        .get_player_subtitle_offset_percent()
        .max(ui.get_player_subtitle_lift())
        .clamp(0.0, 100.0);
    log_command(controller.send(PlaybackCommand::SetSubtitlePosition(f64::from(
        100.0 - from_below,
    ))));
}

/// What was chosen for this film, and for everything that wasn't, what is usual: mpv would keep
/// the film's before it.
/// The first track in that language, whichever way it's written.
fn in_language<'a>(
    language: Option<&str>,
    tracks: impl Iterator<Item = (&'a String, &'a Option<String>)>,
) -> Option<String> {
    let wanted = expand_language_code(language?);
    let mut tracks = tracks;
    tracks
        .find(|(_, language)| language.as_deref().is_some_and(|language| wanted.split(',').any(|one| one.eq_ignore_ascii_case(language))))
        .map(|(id, _)| id.clone())
}

/// (An image doesn't cross threads, so the rows are made where they're used.)
fn show_chapters(ui: &slint::Weak<MainWindow>, rows: Vec<ChapterRow>) {
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        use slint::Model;
        let Some(ui) = ui.upgrade() else { return };
        let before = ui.get_player_chapters();
        let same = before.row_count() == rows.len()
            && rows.iter().enumerate().all(|(index, row)| before.row_data(index).is_some_and(|old| old.seconds == row.seconds as f32));
        let rows: Vec<crate::ChapterItem> = rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| crate::ChapterItem {
                title: row.title.into(),
                time: crate::thumbnail_preview::format_timestamp(row.seconds + 0.5).into(),
                seconds: row.seconds as f32,
                part: row.part,
                picture: before.row_data(index).filter(|_| same).map(|old| old.picture).unwrap_or_default(),
            })
            .collect();
        ui.set_player_chapters(ModelRc::new(VecModel::from(rows)));
    });
}

struct ChapterRow {
    title: String,
    seconds: f64,
    part: f32,
}

/// What the player's title belongs to: a show's own id for each of its episodes.
fn show_of(core: &Arc<Runtime<DesktopEnv, AppModel>>) -> Option<String> {
    let model = core.model().ok()?;
    let selected = model.player.selected.as_ref()?;
    Some(selected.meta_request.as_ref()?.path.id.clone())
}

fn restore_stream_state(
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
    controller: &Arc<OnceLock<PlaybackController>>,
    ui: &slint::Weak<MainWindow>,
    state: &PlaybackState,
) {
    let Some(controller) = controller.get() else {
        return;
    };
    let model = core.model().ok();
    let settings = model.as_ref().map(|m| m.ctx.profile.settings.clone());
    let stream_state = model.and_then(|m| m.player.stream_state.clone());
    // What was chosen for another episode of it goes before what is usual.
    let choice = show_of(core).and_then(|show| crate::player_habits::of(&show)).unwrap_or_default();
    let subtitles = choice.subtitles.as_deref().filter(|language| !language.is_empty());

    if let Some(ref settings) = settings {
        let audio = choice.audio.iter().chain(&settings.audio_language);
        if choice.audio.is_some() || settings.audio_language.is_some() {
            let alang_expanded = audio.map(|language| expand_language_code(language)).collect::<Vec<_>>().join(",");
            log_command(controller.send(PlaybackCommand::SetAudioLanguage(alang_expanded)));
        }
        if let Some(ref sub_lang) = settings.subtitles_language
            && sub_lang != "none"
            && !sub_lang.is_empty()
        {
            let mut slang_expanded = expand_language_code(sub_lang);
            // (The second one is for when there are none in the first.)
            if let Some(second) = settings.secondary_subtitles_language.as_deref().filter(|second| *second != "none" && !second.is_empty()) {
                slang_expanded.push(',');
                slang_expanded.push_str(&expand_language_code(second));
            }
            if let Some(chosen) = subtitles {
                slang_expanded = format!("{},{slang_expanded}", expand_language_code(chosen));
            }
            log_command(controller.send(PlaybackCommand::SetSubtitleLanguage(slang_expanded)));
        } else if let Some(chosen) = subtitles {
            log_command(controller.send(PlaybackCommand::SetSubtitleLanguage(expand_language_code(chosen))));
        }
    }

    // MPV only looks at the languages when it opens a file, and these came just after that.
    let audio_of_choice = || {
        in_language(choice.audio.as_deref(), state.audio_tracks.iter().map(|track| (&track.id, &track.language)))
            .unwrap_or_else(|| "auto".to_owned())
    };
    let subtitles_of_choice = || {
        in_language(subtitles, state.subtitle_tracks.iter().map(|track| (&track.id, &track.language)))
            .unwrap_or_else(|| "auto".to_owned())
    };

    let speed = stream_state.as_ref().and_then(|state| state.playback_speed);
    log_command(controller.send(PlaybackCommand::SetSpeed(f64::from(speed.unwrap_or(1.0)))));

    if let Some(ref stream_state) = stream_state {
        if let Some(ref audio) = stream_state.audio_track {
            log_command(controller.send(PlaybackCommand::SetAudioTrack(Some(audio.id.clone()))));
        } else {
            log_command(controller.send(PlaybackCommand::SetAudioTrack(Some(audio_of_choice()))));
        }
        if let Some(ref subtitle) = stream_state.subtitle_track {
            log_command(
                controller.send(PlaybackCommand::SetSubtitleTrack(Some(subtitle.id.clone()))),
            );
        } else if let Some(chosen) = &choice.subtitles {
            let track = (!chosen.is_empty()).then(subtitles_of_choice);
            log_command(controller.send(PlaybackCommand::SetSubtitleTrack(track)));
        } else if let Some(ref settings) = settings {
            if !settings.subtitles_auto_select
                || settings.subtitles_language.as_deref() == Some("none")
            {
                log_command(controller.send(PlaybackCommand::SetSubtitleTrack(None)));
            } else {
                log_command(
                    controller.send(PlaybackCommand::SetSubtitleTrack(Some("auto".to_string()))),
                );
            }
        }
    } else {
        // No previous stream state exists: apply core default language preferences directly
        log_command(controller.send(PlaybackCommand::SetAudioTrack(Some(audio_of_choice()))));
        if let Some(chosen) = &choice.subtitles {
            let track = (!chosen.is_empty()).then(subtitles_of_choice);
            log_command(controller.send(PlaybackCommand::SetSubtitleTrack(track)));
        } else if let Some(ref settings) = settings {
            if !settings.subtitles_auto_select
                || settings.subtitles_language.as_deref() == Some("none")
            {
                log_command(controller.send(PlaybackCommand::SetSubtitleTrack(None)));
            } else {
                log_command(
                    controller.send(PlaybackCommand::SetSubtitleTrack(Some("auto".to_string()))),
                );
            }
        }
    }

    let weak = ui.clone();
    let subtitle_delay = stream_state
        .as_ref()
        .and_then(|state| state.subtitle_delay)
        .unwrap_or_default();
    let audio_delay = stream_state
        .as_ref()
        .and_then(|state| state.audio_delay)
        .unwrap_or_default();
    let subtitle_size = stream_state
        .as_ref()
        .and_then(|state| state.subtitle_size)
        .or_else(|| Some(f32::from(settings.as_ref()?.subtitles_size)))
        .unwrap_or(100.0);
    let subtitle_offset = stream_state
        .as_ref()
        .and_then(|state| state.subtitle_offset)
        .or_else(|| Some(f32::from(settings.as_ref()?.subtitles_offset)))
        .unwrap_or(5.0);
    log_command(controller.send(PlaybackCommand::SetSubtitleSpeed(1.0)));
    log_command(controller.send(PlaybackCommand::SetSubtitleDelay(subtitle_delay)));
    log_command(controller.send(PlaybackCommand::SetAudioDelay(audio_delay)));
    if let Some(settings) = &settings {
        log_command(controller.send(PlaybackCommand::SetSubtitleStyle(subtitle_style(settings))));
    }
    log_command(controller.send(PlaybackCommand::SetSubtitleScale(
        f64::from(subtitle_size) / 100.0,
    )));
    let controller = controller.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_player_subtitle_delay_seconds(subtitle_delay as f32 / 1_000.0);
            ui.set_player_audio_delay_seconds(audio_delay as f32 / 1_000.0);
            ui.set_player_subtitle_size_percent(subtitle_size);
            ui.set_player_subtitle_offset_percent(subtitle_offset);
            place_subtitles(&ui, &controller);
        }
    });
}

fn schedule_ui_state(
    ui: &slint::Weak<MainWindow>,
    state: &SharedPlaybackState,
    scheduler: &Arc<UiStateScheduler>,
    autohide_task: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: &tokio::runtime::Handle,
) {
    scheduler.generation.fetch_add(1, Ordering::AcqRel);
    enqueue_ui_state(ui, state, scheduler, autohide_task, runtime_handle);
}

fn enqueue_ui_state(
    ui: &slint::Weak<MainWindow>,
    state: &SharedPlaybackState,
    scheduler: &Arc<UiStateScheduler>,
    autohide_task: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: &tokio::runtime::Handle,
) {
    if scheduler.pending.swap(true, Ordering::AcqRel) {
        return;
    }
    let ui = ui.clone();
    let state = state.clone();
    let scheduler = scheduler.clone();
    let failed_scheduler = scheduler.clone();
    let autohide_task = autohide_task.clone();
    let runtime_handle = runtime_handle.clone();
    let result = slint::invoke_from_event_loop(move || {
        let applied_generation = scheduler.generation.load(Ordering::Acquire);
        let snapshot = read_state(&state).clone();
        if let Some(ui) = ui.upgrade() {
            let mut projection = scheduler
                .projection
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            apply_state_to_ui(
                &ui,
                snapshot,
                &mut projection,
                &autohide_task,
                &runtime_handle,
            );
        }
        scheduler.pending.store(false, Ordering::Release);
        if scheduler.generation.load(Ordering::Acquire) != applied_generation {
            enqueue_ui_state(&ui, &state, &scheduler, &autohide_task, &runtime_handle);
        }
    });
    if let Err(error) = result {
        failed_scheduler.pending.store(false, Ordering::Release);
        tracing::error!(%error, "could not enqueue MPV state projection on the Slint event loop");
    }
}

fn apply_state_to_ui(
    ui: &MainWindow,
    state: Arc<PlaybackState>,
    projection: &mut PlayerUiProjectionCache,
    autohide_task: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: &tokio::runtime::Handle,
) {
    let previous = projection.previous.as_deref();
    let was_paused = previous
        .map(|previous| previous.paused)
        .unwrap_or_else(|| ui.get_player_paused());
    let is_paused = state.paused;

    if previous.is_none_or(|previous| previous.loading != state.loading) {
        ui.set_player_loading(state.loading);
    }
    if previous.is_none_or(|previous| previous.buffering != state.buffering) {
        ui.set_player_buffering(state.buffering);
    }
    if previous
        .is_none_or(|previous| previous.cache_buffering_percent != state.cache_buffering_percent)
    {
        ui.set_player_buffering_percent(state.cache_buffering_percent as f32);
    }
    if previous.is_none_or(|previous| previous.paused != is_paused) {
        ui.set_player_paused(is_paused);
    }
    if previous.is_none_or(|previous| previous.started != state.started) {
        // (Its first picture may lie there already.)
        ui.window().request_redraw();
    }
    if previous.is_none_or(|previous| previous.volume != state.volume) {
        // (While it's being turned, what MPV says is where it was a moment ago.)
        if !being_turned() {
            ui.set_player_volume(state.volume as f32);
        }
    }
    if previous.is_none_or(|previous| previous.muted != state.muted) {
        ui.set_player_muted(state.muted);
    }
    if previous.is_none_or(|previous| previous.speed != state.speed) {
        ui.set_player_playback_speed(state.speed as f32);
    }

    let progress = if state.duration > 0.0 {
        (state.time / state.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let previous_progress = previous.map(|previous| {
        if previous.duration > 0.0 {
            (previous.time / previous.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    });
    if previous_progress != Some(progress) {
        ui.set_player_progress(progress);
    }

    let elapsed_second = state.time.round().max(0.0) as u64;
    if previous.is_none_or(|previous| previous.time.round().max(0.0) as u64 != elapsed_second) {
        ui.set_player_elapsed_time_str(format_time(state.time).into());
        say_times(ui, state.duration - state.time, state.speed);
    }
    let duration_second = state.duration.round().max(0.0) as u64;
    if previous.is_none_or(|previous| previous.duration.round().max(0.0) as u64 != duration_second)
    {
        ui.set_player_total_time_str(format_time(state.duration).into());
        ui.set_player_duration_seconds(state.duration.max(0.0) as f32);
    }

    let audio_tracks_changed =
        previous.is_none_or(|previous| previous.audio_tracks != state.audio_tracks);
    if audio_tracks_changed {
        let audio_labels = state
            .audio_tracks
            .iter()
            .map(|track| track_label(&track.title, &track.language, &track.codec))
            .map(SharedString::from)
            .collect::<Vec<_>>();
        ui.set_player_audio_tracks(ModelRc::new(VecModel::from(audio_labels)));
        let audio_language_labels = state
            .audio_tracks
            .iter()
            .map(|track| language_label(track.language.as_deref()))
            .map(SharedString::from)
            .collect::<Vec<_>>();
        ui.set_player_audio_track_languages(ModelRc::new(VecModel::from(audio_language_labels)));
        let audio_detail_labels = state
            .audio_tracks
            .iter()
            .map(|track| {
                track
                    .title
                    .clone()
                    .unwrap_or_else(|| format_name(track.codec.as_deref()))
            })
            .map(SharedString::from)
            .collect::<Vec<_>>();
        ui.set_player_audio_track_labels(ModelRc::new(VecModel::from(audio_detail_labels)));
    }
    if audio_tracks_changed
        || previous.is_none_or(|previous| previous.active_audio_track != state.active_audio_track)
    {
        ui.set_player_active_audio_idx(
            state
                .active_audio_track
                .as_ref()
                .and_then(|active| {
                    state
                        .audio_tracks
                        .iter()
                        .position(|track| &track.id == active)
                })
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
    }

    let subtitle_tracks_changed =
        previous.is_none_or(|previous| previous.subtitle_tracks != state.subtitle_tracks);
    if subtitle_tracks_changed {
        let subtitle_labels = state
            .subtitle_tracks
            .iter()
            .map(subtitle_track_label)
            .map(SharedString::from)
            .collect::<Vec<_>>();
        ui.set_player_subtitles_tracks(ModelRc::new(VecModel::from(subtitle_labels)));
        let subtitle_track_languages = state
            .subtitle_tracks
            .iter()
            .map(|track| language_label(track.language.as_deref()))
            .collect::<Vec<_>>();
        ui.set_player_subtitle_track_languages(ModelRc::new(VecModel::from(
            subtitle_track_languages
                .iter()
                .map(|label| SharedString::from(label.as_str()))
                .collect::<Vec<_>>(),
        )));
        let subtitle_track_origins = state
            .subtitle_tracks
            .iter()
            .map(|track| {
                if !track.external {
                    return "Embedded".to_owned();
                }
                subtitle_origin(track.source_url.as_deref())
                    .unwrap_or_else(|| "External".to_owned())
            })
            .map(SharedString::from)
            .collect::<Vec<_>>();
        ui.set_player_subtitle_track_origins(ModelRc::new(VecModel::from(subtitle_track_origins)));
        let mut subtitle_languages = Vec::<SharedString>::new();
        let mut subtitle_language_track_indices = Vec::<i32>::new();
        for (index, language) in subtitle_track_languages.iter().enumerate() {
            if subtitle_languages
                .iter()
                .any(|existing| existing.as_str() == language)
            {
                continue;
            }
            subtitle_languages.push(language.as_str().into());
            if let Ok(index) = i32::try_from(index) {
                subtitle_language_track_indices.push(index);
            }
        }
        ui.set_player_subtitle_languages(ModelRc::new(VecModel::from(subtitle_languages)));
        ui.set_player_subtitle_language_track_indices(ModelRc::new(VecModel::from(
            subtitle_language_track_indices,
        )));
    }
    if state.loaded {
        let on = state.active_subtitle_track.as_ref().and_then(|active| state.subtitle_tracks.iter().find(|track| &track.id == active));
        crate::subtitle_sync::on(ui, on.and_then(|track| track.source_url.as_deref()), state.duration);
    }
    if subtitle_tracks_changed
        || previous
            .is_none_or(|previous| previous.active_subtitle_track != state.active_subtitle_track)
    {
        ui.set_player_active_subtitle_idx(
            state
                .active_subtitle_track
                .as_ref()
                .and_then(|active| {
                    state
                        .subtitle_tracks
                        .iter()
                        .position(|track| &track.id == active)
                })
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
    }
    if subtitle_tracks_changed
        || previous.is_none_or(|previous| {
            previous.active_secondary_subtitle_track != state.active_secondary_subtitle_track
        })
    {
        ui.set_player_active_secondary_subtitle_idx(
            state
                .active_secondary_subtitle_track
                .as_ref()
                .and_then(|active| {
                    state
                        .subtitle_tracks
                        .iter()
                        .position(|track| &track.id == active)
                })
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
    }

    if previous.is_none_or(|previous| previous.ab_loop_a != state.ab_loop_a) {
        ui.set_player_ab_loop_a(state.ab_loop_a.unwrap_or(-1.0) as f32);
    }
    if previous.is_none_or(|previous| previous.ab_loop_b != state.ab_loop_b) {
        ui.set_player_ab_loop_b(state.ab_loop_b.unwrap_or(-1.0) as f32);
    }
    if previous.is_none_or(|previous| previous.hdr_mode != state.hdr_mode) {
        ui.set_player_hdr_mode(hdr_mode_index(state.hdr_mode));
    }
    if previous.is_none_or(|previous| previous.video_aspect != state.video_aspect) {
        ui.set_player_video_aspect(state.video_aspect as f32);
    }
    if previous.is_none_or(|previous| previous.hdr_content != state.hdr_content) {
        ui.set_player_hdr_content(state.hdr_content);
    }
    if previous.is_none_or(|previous| {
        previous.hdr_passthrough_available != state.hdr_passthrough_available
    }) {
        ui.set_player_hdr_passthrough_available(state.hdr_passthrough_available);
    }

    if previous.is_none_or(|previous| previous.video_format != state.video_format) {
        ui.set_player_video_format(format_name(state.video_format.as_deref()).into());
    }
    if previous.is_none_or(|previous| previous.audio_format != state.audio_format) {
        ui.set_player_audio_format(format_name(state.audio_format.as_deref()).into());
    }
    if previous.is_none_or(|previous| previous.file_format != state.file_format) {
        ui.set_player_file_format(format_name(state.file_format.as_deref()).into());
    }
    if previous.is_none_or(|previous| previous.hardware_decoder != state.hardware_decoder) {
        ui.set_player_hwdec(state.hardware_decoder.as_deref().unwrap_or_default().into());
    }

    let buffered_percent = if state.duration > 0.0 {
        ((state.buffered_until / state.duration) * 100.0).clamp(0.0, 100.0) as f32
    } else {
        0.0
    };
    let previous_buffered_percent = previous.map(|previous| {
        if previous.duration > 0.0 {
            ((previous.buffered_until / previous.duration) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        }
    });
    if previous_buffered_percent != Some(buffered_percent) {
        ui.set_player_buffered_percent(buffered_percent);
    }

    if was_paused && !is_paused {
        reset_autohide_timer(ui, autohide_task, runtime_handle);
    }
    projection.previous = Some(state);
}

fn install_renderer(
    ui: &MainWindow,
    source: RenderSource,
    playback_state: SharedPlaybackState,
    session: Arc<Mutex<SessionState>>,
    controller: PlaybackController,
    shader_coordinator: SharedShaderCoordinator,
) -> anyhow::Result<()> {
    tracing::info!(
        backend = "winit",
        renderer = "skia-opengl",
        "installing MPV renderer"
    );
    let window_weak = ui.as_weak();
    let mut context: Option<RenderContext> = None;
    let mut prewarm_spawned = false;
    let mut render_target_ready = false;
    let mut initial_surface_logged = false;
    let mut last_reported_load = None;
    // The film that a picture was drawn for already, by when it was asked for.
    let mut drawn_for: Option<Option<Instant>> = None;
    let mut last_player_visible = None;
    let mut context_initialization_attempted = false;
    let mut missing_context_logged = false;
    let mut allocated_size: Option<(i32, i32)> = None;
    let mut pending_size: Option<(i32, i32)> = None;
    let mut pending_size_since = Instant::now();
    ui.window()
        .set_rendering_notifier(move |state, graphics_api| {
            let is_rendering_setup = matches!(&state, slint::RenderingState::RenderingSetup);
            let is_after_rendering = matches!(&state, slint::RenderingState::AfterRendering);

            if is_rendering_setup {
                tracing::info!(?graphics_api, "Slint rendering setup started");
                context_initialization_attempted = false;
            }

            // Slint's GL context is live once the notifier runs, so this is the
            // safe point to warm the driver on a background thread without
            // blocking the UI thread's own context creation. Creating the MPV
            // context below waits on `gpu_prewarm::is_ready()`.
            if !prewarm_spawned {
                prewarm_spawned = true;
                let redraw_weak = window_weak.clone();
                crate::gpu_prewarm::spawn(move || {
                    let redraw_weak = redraw_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = redraw_weak.upgrade() {
                            ui.window().request_redraw();
                        }
                    });
                });
            }

            // Fast startup deliberately installs MPV after the first window is
            // visible. In that case Slint's one-shot RenderingSetup notification
            // has already occurred, but its OpenGL context is equally current in
            // AfterRendering. Initialize there once, then request a new frame so
            // MPV draws in BeforeRendering and Slint composites the texture in
            // that same frame.
            if context.is_none()
                && !context_initialization_attempted
                && (is_rendering_setup || is_after_rendering)
                && crate::gpu_prewarm::is_ready()
            {
                context_initialization_attempted = true;
                if !is_rendering_setup {
                    tracing::info!(
                        ?graphics_api,
                        "initializing deferred MPV render context after Slint rendering"
                    );
                }
                if let Some(ui) = window_weak.upgrade() {
                    match create_render_context(&source, &window_weak, graphics_api) {
                        Ok(mut render_context) => {
                            let diagnostics = render_context.open_gl_diagnostics();
                            let capability = match diagnostics.video_shader_support() {
                                playback_mpv::VideoShaderSupport::Supported => {
                                    crate::shaders::ShaderContextCapability::Supported
                                }
                                playback_mpv::VideoShaderSupport::Unsupported(reason) => {
                                    crate::shaders::ShaderContextCapability::Unsupported(reason)
                                }
                            };
                            let shader_update = {
                                let mut coordinator = lock_shader_coordinator(&shader_coordinator);
                                coordinator.set_context_capability(capability)
                            };
                            tracing::info!(
                                backend = "winit",
                                renderer = "skia-opengl",
                                profile = ?diagnostics.profile,
                                context_profile = ?diagnostics.context_profile,
                                gl_major = diagnostics.major,
                                gl_minor = diagnostics.minor,
                                shader_support = ?diagnostics.video_shader_support(),
                                desired_preset = ?lock_shader_coordinator(&shader_coordinator)
                                    .desired_preset(),
                                effective_preset = ?shader_update.projection.active_preset,
                                "validated shared OpenGL shader capability"
                            );
                            dispatch_shader_update(&controller, &window_weak, shader_update);
                            match ensure_render_target(&ui, &mut render_context) {
                                Ok(ready) => render_target_ready = ready,
                                Err(error) => tracing::error!(
                                    %error,
                                    "MPV video render target creation failed"
                                ),
                            }
                            let size = ui.window().size();
                            allocated_size = Some((
                                i32::try_from(size.width).unwrap_or(i32::MAX),
                                i32::try_from(size.height).unwrap_or(i32::MAX),
                            ));
                            pending_size = allocated_size;
                            pending_size_since = Instant::now();
                            context = Some(render_context);
                            missing_context_logged = false;
                            tracing::info!("MPV OpenGL render context created");
                            if !is_rendering_setup {
                                ui.window().request_redraw();
                            }
                        }
                        Err(error) => {
                            tracing::error!(%error, "could not create MPV render context")
                        }
                    }
                } else {
                    context_initialization_attempted = false;
                }
            }

            match state {
                slint::RenderingState::RenderingSetup => {}
                slint::RenderingState::BeforeRendering => {
                    let Some(ui) = window_weak.upgrade() else {
                        return;
                    };
                    let player_visible = ui.get_show_player() || ui.get_live_corner();
                    if last_player_visible != Some(player_visible) {
                        last_player_visible = Some(player_visible);
                        tracing::info!(player_visible, "player render visibility changed");
                    }
                    if context.is_none() && player_visible && !missing_context_logged {
                        missing_context_logged = true;
                        tracing::warn!(
                            "player is visible but the MPV render context is unavailable"
                        );
                    }
                    if !player_visible {
                        if let Some(context) = context.as_mut()
                            && let Err(error) = context.process_updates(false)
                        {
                            tracing::error!(%error, "MPV hidden-frame update processing failed");
                        }
                        return;
                    }

                    if let Some(context) = context.as_mut() {
                        let size = ui.window().size();
                        let requested_size = (
                            i32::try_from(size.width).unwrap_or(i32::MAX),
                            i32::try_from(size.height).unwrap_or(i32::MAX),
                        );
                        if pending_size != Some(requested_size) {
                            pending_size = Some(requested_size);
                            pending_size_since = Instant::now();
                        }
                        let resize_settled =
                            pending_size_since.elapsed() >= Duration::from_millis(100);
                        if !context.has_video_textures()
                            || (allocated_size != Some(requested_size) && resize_settled)
                        {
                            match ensure_render_target_size(&ui, context, requested_size) {
                                Ok(ready) => {
                                    render_target_ready = ready;
                                    allocated_size = Some(requested_size);
                                }
                                Err(error) => tracing::error!(
                                    %error,
                                    "MPV video render target creation failed"
                                ),
                            }
                        }
                    } else {
                        render_target_ready = false;
                    }
                    if !render_target_ready {
                        return;
                    }
                    let size = ui.window().size();
                    if let Some(context) = context.as_mut() {
                        // Only a film that's shown whole has black beside it.
                        let whole = ui.get_player_video_scale_mode() == 0
                            && !ui.get_player_pip_active();
                        context.set_ambient(playback_mpv::AmbientLight {
                            strength: match ui.get_player_ambient_light() {
                                0 => 0.0,
                                1 => 0.5,
                                _ => 0.9,
                            },
                            aspect: if whole { ui.get_player_video_aspect() } else { 0.0 },
                        });
                        // Until its picture is there: which film is waited for.
                        let awaited = (!ui.get_player_has_video_frame())
                            .then(|| lock_session(&session).load_requested_at);
                        let render_result = context.render();
                        if context.ambient_moves() {
                            ui.window().request_redraw();
                        }
                        if let Some(code) = context.take_gl_error() {
                            tracing::error!(
                                code = format_args!("{code:#x}"),
                                "OpenGL error after MPV render"
                            );
                        }
                        match render_result {
                            Ok(RenderOutcome::Rendered {
                                texture,
                                frame_ready,
                            }) => {
                                let image = unsafe {
                                    BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(
                                        texture.texture_id(),
                                        (texture.width(), texture.height()).into(),
                                    )
                                }
                                .origin(BorrowedOpenGLTextureOrigin::TopLeft)
                                .build();
                                ui.set_player_video_frame(image);
                                crate::performance::counters().record_mpv_frame_published();

                                let playable_frame =
                                    frame_ready && read_state(&playback_state).loaded;
                                if playable_frame && awaited.is_some() {
                                    drawn_for = awaited;
                                }

                                if !initial_surface_logged {
                                    initial_surface_logged = true;
                                    tracing::info!(
                                        width = size.width,
                                        height = size.height,
                                        texture_id = texture.texture_id().get(),
                                        "initial MPV video surface submitted to Slint"
                                    );
                                }
                                let load_started_at = playable_frame
                                    .then(|| lock_session(&session).load_requested_at)
                                    .flatten();
                                if load_started_at.is_some()
                                    && load_started_at != last_reported_load
                                {
                                    last_reported_load = load_started_at;
                                    tracing::info!(
                                        width = size.width,
                                        height = size.height,
                                        texture_id = texture.texture_id().get(),
                                        load_to_first_frame_ms = load_started_at
                                            .map(|started_at| started_at.elapsed().as_millis()),
                                        "first post-load MPV video frame submitted to Slint"
                                    );
                                }
                            }
                            Ok(RenderOutcome::NoFrame) => {
                                tracing::trace!("MPV has no new frame to render");
                            }
                            Err(error) => {
                                tracing::error!(
                                    %error,
                                    width = size.width,
                                    height = size.height,
                                    "MPV frame rendering failed"
                                );
                            }
                        }
                        // (mpv draws black before a film's first picture: the title's own one
                        // stays until that is really out.)
                        if let Some(asked) = awaited
                            && drawn_for == awaited
                        {
                            let state = read_state(&playback_state);
                            let begun = state
                                .started
                                .is_some_and(|started| asked.is_none_or(|asked| started > asked));
                            // (And never in the way of one that plays without having said so.)
                            let long_ago =
                                asked.is_some_and(|asked| asked.elapsed() > Duration::from_secs(20));
                            if begun || (long_ago && state.loaded && !state.buffering) {
                                ui.set_player_has_video_frame(true);
                            }
                        }
                    }
                }
                slint::RenderingState::AfterRendering => {}
                slint::RenderingState::RenderingTeardown => {
                    tracing::info!("Slint rendering teardown started");
                    let teardown_window = window_weak.clone();
                    if let Err(error) = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = teardown_window.upgrade() {
                            ui.set_player_video_frame(slint::Image::default());
                            ui.set_player_has_video_frame(false);
                        }
                    }) {
                        tracing::debug!(%error, "could not queue MPV surface teardown update");
                    }
                    context = None;
                    let shader_update = {
                        let mut coordinator = lock_shader_coordinator(&shader_coordinator);
                        coordinator.context_torn_down()
                    };
                    dispatch_shader_update(&controller, &window_weak, shader_update);
                    render_target_ready = false;
                    initial_surface_logged = false;
                    last_reported_load = None;
                    last_player_visible = None;
                    context_initialization_attempted = false;
                    missing_context_logged = false;
                    allocated_size = None;
                    pending_size = None;
                }
                _ => {}
            }
        })
        .map_err(|error| anyhow!("Slint renderer cannot host MPV: {error}"))?;
    // Installing the notifier after first paint must still produce a callback,
    // even when the loading page is otherwise static.
    ui.window().request_redraw();
    Ok(())
}

fn create_render_context(
    source: &RenderSource,
    window_weak: &slint::Weak<MainWindow>,
    graphics_api: &slint::GraphicsAPI<'_>,
) -> anyhow::Result<RenderContext> {
    let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = graphics_api else {
        return Err(anyhow!(
            "MPV requires Slint's NativeOpenGL renderer, got {graphics_api:?}"
        ));
    };
    let redraw_weak = window_weak.clone();
    let render_context = source.create_context(get_proc_address, move || {
        crate::performance::counters().record_mpv_redraw_post();
        let redraw_weak = redraw_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = redraw_weak.upgrade()
                && (ui.get_show_player() || ui.get_live_corner())
            {
                ui.window().request_redraw();
            }
        });
    })?;
    let diagnostics = render_context.open_gl_diagnostics();
    tracing::info!(
        vendor = %diagnostics.vendor,
        renderer = %diagnostics.renderer,
        version = %diagnostics.version,
        gl_major = diagnostics.major,
        gl_minor = diagnostics.minor,
        profile = ?diagnostics.profile,
        context_profile = ?diagnostics.context_profile,
        glsl_version = %diagnostics.shading_language_version,
        shader_support = ?diagnostics.video_shader_support(),
        "MPV is sharing Slint's OpenGL context"
    );
    Ok(render_context)
}

fn ensure_render_target(ui: &MainWindow, context: &mut RenderContext) -> anyhow::Result<bool> {
    let size = ui.window().size();
    let width = i32::try_from(size.width)?;
    let height = i32::try_from(size.height)?;
    ensure_render_target_size(ui, context, (width, height))
}

fn ensure_render_target_size(
    ui: &MainWindow,
    context: &mut RenderContext,
    (width, height): (i32, i32),
) -> anyhow::Result<bool> {
    let start = std::time::Instant::now();
    if context.ensure_video_textures(width, height)? {
        // A previous borrowed image must not outlive targets discarded by a
        // resize. The next completed frame installs the new texture.
        ui.set_player_video_frame(slint::Image::default());
        tracing::info!(
            width,
            height,
            elapsed_ms = start.elapsed().as_millis(),
            "double-buffered MPV video targets created"
        );
    }
    Ok(context.has_video_textures())
}

fn resume_time(player: &Player) -> Option<f64> {
    let selected_video = player
        .selected
        .as_ref()?
        .stream_request
        .as_ref()?
        .path
        .id
        .as_str();
    let item = player.library_item.as_ref()?;
    if item.state.video_id.as_deref() != Some(selected_video) {
        return None;
    }
    position::resume(item.state.time_offset, item.state.duration)
}

fn play_next(core: &Arc<Runtime<DesktopEnv, AppModel>>) -> bool {
    let selected = core.model().ok().and_then(|model| {
        let current = model.player.selected.as_ref()?;
        let next_video = model.player.next_video.as_ref()?;
        // (Downloaded: from this PC.)
        let next_stream = crate::offline::stream(&next_video.id).or_else(|| model.player.next_stream.clone())?;
        let mut stream_request = current.stream_request.clone();
        if let Some(request) = stream_request.as_mut() {
            request.path.id = next_video.id.clone();
        }
        let subtitles_path = current.subtitles_path.as_ref().map(|path| ResourcePath {
            id: next_video.id.clone(),
            ..path.clone()
        });
        Some(Selected {
            stream: next_stream,
            stream_request,
            meta_request: current.meta_request.clone(),
            subtitles_path,
        })
    });
    let Some(selected) = selected else {
        return false;
    };
    dispatch_player(core, ActionPlayer::NextVideo);
    core.dispatch(RuntimeAction {
        field: None,
        action: Action::Load(ActionLoad::Player(Box::new(selected))),
    });
    true
}

fn update_stream_state(
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
    update: impl FnOnce(&mut StreamItemState),
) {
    let mut state = core
        .model()
        .ok()
        .and_then(|model| model.player.stream_state.clone())
        .unwrap_or_default();
    update(&mut state);
    dispatch_player(core, ActionPlayer::StreamStateChanged { state });
}

fn dispatch_player(core: &Arc<Runtime<DesktopEnv, AppModel>>, action: ActionPlayer) {
    core.dispatch(RuntimeAction {
        field: None,
        action: Action::Player(action),
    });
}

fn resolve_config_dir() -> PathBuf {
    crate::paths::get().mpv().to_path_buf()
}

/// Rewrites a YouTube selection back to its watch URL so MPV's `ytdl_hook`
/// resolves it instead of the streaming server.
///
/// The server can only redirect to a single progressive rendition, and YouTube
/// caps those at 360p; the hook merges the separate adaptive video and audio
/// tracks and so reaches the source quality.
fn youtube_watch_url(
    stream: &stremio_core::types::resource::Stream<
        stremio_core::types::streams::ConvertedStreamSource,
    >,
) -> Option<String> {
    match &stream.source {
        stremio_core::types::streams::ConvertedStreamSource::YouTube { yt_id, .. } => {
            Some(format!("https://www.youtube.com/watch?v={yt_id}"))
        }
        _ => None,
    }
}

/// Where MPV's `ytdl_hook` should look for `yt-dlp`.
///
/// The streaming server owns the binary — it downloads and refreshes it — so the
/// path is taken from there rather than guessed, and [`None`] simply means the
/// hook can find `yt-dlp` on `PATH` without help.
fn resolve_ytdl_path() -> Option<PathBuf> {
    stream_server::ytdlp::player_path(crate::paths::get().streaming_server())
}

fn resolve_spatial_audio_sofa_path(config_dir: &std::path::Path) -> Option<PathBuf> {
    std::env::var_os("STREMIO_SOFA_PATH")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(config_dir.join("hrtf").join("default.sofa")))
}

fn format_time(seconds: f64) -> String {
    let total = seconds.round().max(0.0) as u64;
    let hours = total / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn track_label<'a>(
    title: &'a Option<String>,
    language: &'a Option<String>,
    codec: &'a Option<String>,
) -> &'a str {
    title
        .as_deref()
        .or(language.as_deref())
        .or(codec.as_deref())
        .unwrap_or("Unknown track")
}

/// mpv's name for a format, as people write it: "hevc" is HEVC, "eac3" Dolby Digital Plus.
fn format_name(raw: Option<&str>) -> String {
    let raw = raw.unwrap_or_default();
    let first = raw.split([',', ' ']).next().unwrap_or_default().to_ascii_lowercase();
    match first.as_str() {
        "h264" | "avc" => "H.264",
        "hevc" | "h265" => "HEVC",
        "av1" => "AV1",
        "vp8" => "VP8",
        "vp9" => "VP9",
        "vc1" => "VC-1",
        "mpeg2video" => "MPEG-2",
        "mpeg4" => "MPEG-4",
        "aac" => "AAC",
        "ac3" => "Dolby Digital",
        "eac3" => "Dolby Digital Plus",
        "truehd" => "Dolby TrueHD",
        "dts" | "dca" => "DTS",
        "flac" => "FLAC",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "mp3" => "MP3",
        "matroska" | "mkv" => "MKV",
        "mov" | "mp4" => "MP4",
        "mpegts" => "MPEG-TS",
        "avi" => "AVI",
        "webm" => "WebM",
        "hls" => "HLS",
        other if other.starts_with("pcm") => "PCM",
        _ => raw,
    }
    .to_owned()
}

/// stremio-web treats a subtitle label as usable only when it is non-empty and
/// is not a URL (`hasValidLabel`), otherwise it shows the language name. Add-on
/// subtitles carry their URL as the label, and that is what MPV reports back as
/// the track title, so without this the menu lists raw links.
fn subtitle_track_label(track: &playback_mpv::SubtitleTrack) -> String {
    track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty() && !title.starts_with("http"))
        .map_or_else(
            || language_label(track.language.as_deref()),
            ToOwned::to_owned,
        )
}

fn language_label(language: Option<&str>) -> String {
    let raw = language.map(str::trim).filter(|value| !value.is_empty());
    let Some(raw) = raw else {
        return "Unknown".to_owned();
    };
    let normalized = raw
        .split(['-', '_'])
        .next()
        .unwrap_or(raw)
        .to_ascii_lowercase();
    match normalized.as_str() {
        "ar" | "ara" => "Arabic",
        "bg" | "bul" => "Bulgarian",
        "cs" | "ces" | "cze" => "Czech",
        "da" | "dan" => "Danish",
        "de" | "deu" | "ger" => "German",
        "el" | "ell" | "gre" => "Greek",
        "en" | "eng" => "English",
        "es" | "spa" => "Spanish",
        "et" | "est" => "Estonian",
        "fa" | "fas" | "per" => "Persian",
        "fi" | "fin" => "Finnish",
        "fr" | "fra" | "fre" => "French",
        "he" | "heb" => "Hebrew",
        "hi" | "hin" => "Hindi",
        "hr" | "hrv" => "Croatian",
        "hu" | "hun" => "Hungarian",
        "id" | "ind" => "Indonesian",
        "it" | "ita" => "Italian",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        "lt" | "lit" => "Lithuanian",
        "lv" | "lav" => "Latvian",
        "nl" | "nld" | "dut" => "Dutch",
        "no" | "nor" => "Norwegian",
        "pl" | "pol" => "Polish",
        "pt" | "por" => "Portuguese",
        "ro" | "ron" | "rum" => "Romanian",
        "ru" | "rus" => "Russian",
        "sk" | "slk" | "slo" => "Slovak",
        "sl" | "slv" => "Slovenian",
        "sr" | "srp" => "Serbian",
        "sv" | "swe" => "Swedish",
        "th" | "tha" => "Thai",
        "tr" | "tur" => "Turkish",
        "uk" | "ukr" => "Ukrainian",
        "vi" | "vie" => "Vietnamese",
        "zh" | "zho" | "chi" => "Chinese",
        "und" | "unknown" => "Unknown",
        _ if raw.chars().count() > 3 => raw,
        _ => return raw.to_ascii_uppercase(),
    }
    .to_owned()
}

fn send_or_show(
    controller: &PlaybackController,
    command: PlaybackCommand,
    ui: &slint::Weak<MainWindow>,
) {
    if let Err(error) = controller.send(command) {
        show_player_error(ui, error.to_string());
    }
}

fn log_command(result: Result<(), playback_mpv::MpvError>) {
    if let Err(error) = result {
        tracing::error!(%error, "MPV command failed");
    }
}

fn show_player_error(ui: &slint::Weak<MainWindow>, message: String) {
    tracing::error!(error = %message, "player error shown in UI");
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            ui.set_player_loading(false);
            ui.set_player_buffering(false);
            ui.set_player_has_video_frame(false);
            ui.set_player_error(message.into());
        }
    });
}

fn lock_session(session: &Mutex<SessionState>) -> std::sync::MutexGuard<'_, SessionState> {
    session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cancel_sleep_timer(session: &mut SessionState) {
    if let Some(timer) = session.sleep_timer.take() {
        timer.cancellation.cancel();
    }
    if let Some(task) = session.sleep_task.take() {
        task.abort();
    }
    session.preserve_end_timer_for_next_load = false;
}

fn read_state(
    state: &RwLock<Arc<PlaybackState>>,
) -> std::sync::RwLockReadGuard<'_, Arc<PlaybackState>> {
    state
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_statistics_poll(
    poll: &Mutex<Option<StatisticsPoll>>,
) -> std::sync::MutexGuard<'_, Option<StatisticsPoll>> {
    poll.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cancel_statistics_poll(poll: &Mutex<Option<StatisticsPoll>>) {
    if let Some(poll) = lock_statistics_poll(poll).take() {
        poll.cancellation.cancel();
    }
}

fn unload_player(
    controller: &PlaybackController,
    core: &Arc<Runtime<DesktopEnv, AppModel>>,
    statistics_poll: &Mutex<Option<StatisticsPoll>>,
    session: &Mutex<SessionState>,
    discord_rpc: &Arc<crate::discord::DiscordRpc>,
    thumbnails: &crate::thumbnail_preview::ThumbnailPreview,
) {
    cancel_statistics_poll(statistics_poll);
    let mut current = lock_session(session);
    if let Some(task) = current.tidb_task.take() {
        task.abort();
    }
    if let Some(task) = current.recovery_task.take() {
        task.abort();
    }
    cancel_sleep_timer(&mut current);
    let next_generation = current.playback_generation.wrapping_add(1);
    *current = SessionState {
        playback_generation: next_generation,
        ..SessionState::default()
    };
    drop(current);
    thumbnails.unload(next_generation);
    let _ = discord_rpc.clear_activity();
    log_command(controller.send(PlaybackCommand::Stop));
    core.dispatch(RuntimeAction {
        field: Some(AppModelField::Player),
        action: Action::Unload,
    });
}

fn lock_autohide_task(
    task: &Mutex<Option<tokio::task::JoinHandle<()>>>,
) -> std::sync::MutexGuard<'_, Option<tokio::task::JoinHandle<()>>> {
    task.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether we have hidden the OS pointer for the player's idle state.
///
/// The cursor is global window state — one main window, one pointer — so a
/// single flag lets both the activity and the autohide-timer paths flip it
/// without threading extra state through the event plumbing. It also coalesces
/// calls: `set_player_cursor_hidden` only touches winit on an actual
/// transition, never on every mouse-move activity tick.
static PLAYER_CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Show or hide the OS pointer over the video surface.
///
/// Slint's declarative `mouse-cursor` (see `player.slint`) is only pushed to
/// the OS while a pointer event is being dispatched — the core recomputes the
/// cursor exclusively inside `process_mouse_input`. The inactivity timer fires
/// with no pointer event, so the `mouse-cursor: none` binding never reaches the
/// window on its own; we have to drive it here instead.
///
/// winit's `set_cursor_visible` is not free — on Windows it hops to the window
/// thread and blocks on the reply — so skip it whenever the state already
/// matches, and only remember the new state once the window actually applied it.
fn set_player_cursor_hidden(ui: &MainWindow, hidden: bool) {
    if PLAYER_CURSOR_HIDDEN.load(Ordering::Relaxed) == hidden {
        return;
    }
    let applied = ui
        .window()
        .with_winit_window(|window| window.set_cursor_visible(!hidden))
        .is_some();
    if applied {
        PLAYER_CURSOR_HIDDEN.store(hidden, Ordering::Relaxed);
    }
}

fn reset_autohide_timer(
    ui: &MainWindow,
    autohide_task: &Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    runtime_handle: &tokio::runtime::Handle,
) {
    let is_paused = ui.get_player_paused();

    // 1. Ensure controls and the pointer are visible when activity is triggered
    ui.set_player_controls_visible(true);
    set_player_cursor_hidden(ui, false);

    // 2. Abort the previous timer task if any
    if let Some(handle) = lock_autohide_task(autohide_task).take() {
        handle.abort();
    }

    // 3. If playing, spawn a new timer to auto-hide controls after 3 seconds
    if !is_paused {
        let weak_ui = ui.as_weak();
        *lock_autohide_task(autohide_task) = Some(runtime_handle.spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_secs(3)).await;
            // Someone looking for a place on the timeline gets a little longer.
            let (tell, told) = tokio::sync::oneshot::channel();
            let asked = weak_ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let _ = tell.send(asked.upgrade().is_some_and(|ui| ui.get_player_on_timeline()));
            });
            if told.await.unwrap_or(false) {
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak_ui.upgrade()
                    && !ui.get_player_paused()
                    && ui.get_player_error().is_empty()
                    && !ui.get_player_show_subtitles_menu()
                    && !ui.get_player_show_audio_menu()
                    && !ui.get_player_show_speed_menu()
                    && !ui.get_player_show_stats_menu()
                    && !ui.get_player_show_options_menu()
                    && !ui.get_player_show_playlist_drawer()
                    && !ui.get_player_show_chapters()
                    && !ui.get_player_show_context_menu()
                {
                    ui.set_player_controls_visible(false);
                    ui.invoke_player_seek_leave();
                    set_player_cursor_hidden(&ui, true);
                }
            });
        }));
    }
}

#[cfg(test)]
mod player_title_tests {
    use super::{episode_line, format_player_title};
    use stremio_core::{
        models::{
            common::{Loadable, ResourceLoadable},
            player::{Player, Selected},
        },
        types::{
            addon::{ResourcePath, ResourceRequest},
            library::{LibraryBucket, LibraryItem, LibraryItemState},
            resource::{
                MetaItem, MetaItemBehaviorHints, MetaItemPreview, SeriesInfo, Stream, StreamSource,
                Video,
            },
        },
    };
    use url::Url;

    fn mock_stream() -> Stream {
        Stream {
            source: StreamSource::Url {
                url: Url::parse("https://example.com/video.mp4").expect("valid stream URL"),
            },
            name: None,
            description: None,
            thumbnail: None,
            subtitles: vec![],
            behavior_hints: Default::default(),
        }
    }

    fn mock_request(resource: &str, r#type: &str, id: &str) -> ResourceRequest {
        ResourceRequest::new(
            Url::parse("https://example.com/manifest.json").expect("valid manifest URL"),
            ResourcePath::without_extra(resource, r#type, id),
        )
    }

    fn mock_player_with_meta(
        meta_name: &str,
        is_movie: bool,
        videos: Vec<Video>,
        video_id: &str,
    ) -> Player {
        let default_video_id = if is_movie {
            Some(video_id.to_string())
        } else {
            None
        };

        let meta_item = MetaItem {
            preview: MetaItemPreview {
                id: "tt12345".to_string(),
                r#type: if is_movie { "movie" } else { "series" }.to_string(),
                name: meta_name.to_string(),
                poster: None,
                background: None,
                logo: None,
                description: None,
                release_info: None,
                runtime: None,
                released: None,
                poster_shape: Default::default(),
                links: vec![],
                trailer_streams: vec![],
                behavior_hints: MetaItemBehaviorHints {
                    default_video_id,
                    ..Default::default()
                },
            },
            videos,
        };

        let media_type = if is_movie { "movie" } else { "series" };
        let stream_request = mock_request("stream", media_type, video_id);
        let meta_request = mock_request("meta", media_type, "tt12345");

        let selected = Selected {
            stream: mock_stream(),
            stream_request: Some(stream_request),
            meta_request: Some(meta_request.clone()),
            subtitles_path: None,
        };

        Player {
            selected: Some(selected),
            meta_item: Some(ResourceLoadable {
                request: meta_request,
                content: Some(Loadable::Ready(meta_item)),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_episode_is_named_as_apple_does() {
        assert_eq!(episode_line(1, 3, "Fog"), "S1, E3 · Fog");
        assert_eq!(episode_line(2, 10, ""), "S2, E10");
        assert_eq!(episode_line(0, 2, "Making Of"), "Special 2 · Making Of");
        assert_eq!(episode_line(0, 0, "Pilot"), "Pilot");
    }

    #[test]
    fn movie_title_returns_meta_name() {
        let player = mock_player_with_meta("Tenet", true, vec![], "tt6723592");
        let title = format_player_title(&player, None);
        assert_eq!(title, Some("Tenet".to_string()));
    }

    #[test]
    fn series_episode_formats_with_title_and_season_episode() {
        let video = Video {
            id: "tt12345:1:1".to_string(),
            title: "Pilot".to_string(),
            released: None,
            overview: None,
            thumbnail: None,
            streams: vec![],
            series_info: Some(SeriesInfo {
                season: 1,
                episode: 1,
            }),
            trailer_streams: vec![],
        };
        let player = mock_player_with_meta("Breaking Bad", false, vec![video], "tt12345:1:1");
        let title = format_player_title(&player, None);
        assert_eq!(title, Some("Breaking Bad - Pilot (1x1)".to_string()));
    }

    #[test]
    fn series_episode_without_unique_title_formats_season_episode() {
        let video = Video {
            id: "tt12345:1:2".to_string(),
            title: "Breaking Bad".to_string(),
            released: None,
            overview: None,
            thumbnail: None,
            streams: vec![],
            series_info: Some(SeriesInfo {
                season: 1,
                episode: 2,
            }),
            trailer_streams: vec![],
        };
        let player = mock_player_with_meta("Breaking Bad", false, vec![video], "tt12345:1:2");
        let title = format_player_title(&player, None);
        assert_eq!(title, Some("Breaking Bad (1x2)".to_string()));
    }

    #[test]
    fn fallback_to_library_item_name_when_meta_not_ready() {
        let stream_request = mock_request("stream", "series", "tt999:1:1");
        let selected = Selected {
            stream: mock_stream(),
            stream_request: Some(stream_request),
            meta_request: None,
            subtitles_path: None,
        };
        let player = Player {
            selected: Some(selected),
            ..Default::default()
        };
        let mut library = LibraryBucket::new(None, vec![]);
        library.items.insert(
            "tt999".to_string(),
            LibraryItem {
                id: "tt999".to_string(),
                r#type: "series".to_string(),
                name: "The Mandalorian".to_string(),
                poster: None,
                poster_shape: Default::default(),
                removed: false,
                temp: false,
                ctime: None,
                mtime: chrono::Utc::now(),
                state: LibraryItemState::default(),
                behavior_hints: Default::default(),
            },
        );

        let title = format_player_title(&player, Some(&library));
        assert_eq!(title, Some("The Mandalorian".to_string()));
    }
}
