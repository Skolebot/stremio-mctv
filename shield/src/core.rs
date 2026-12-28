//! Stremio's own engine: the account, the library, the add-ons.

use crate::env::{self, TvEnv};
use futures::StreamExt;
use std::sync::OnceLock;
use stremio_core::{
    Model,
    constants::*,
    models::{
        calendar::Calendar,
        catalogs_with_extra::{CatalogsWithExtra, Selected as Catalogs},
        continue_watching_preview::ContinueWatchingPreview,
        ctx::Ctx,
        link::Link,
        local_search::LocalSearch,
        meta_details::{MetaDetails, Selected as Film},
        player::Player,
    },
    runtime::{
        Env, EnvError, Runtime, RuntimeAction, RuntimeEvent,
        msg::{Action, ActionCatalogsWithExtra, ActionCtx, ActionLink, ActionLoad, ActionMetaDetails, ActionPlayer, ActionSearch},
    },
    types::{
        addon::{AggrRequest, ExtraValue, ResourcePath, ResourceRequest, ResourceResponse},
        api::{AuthRequest, LinkAuthKey},
        events::DismissedEventsBucket,
        library::LibraryBucket,
        notifications::NotificationsBucket,
        profile::Profile,
        resource::{MetaItemPreview, Stream, Video},
        search_history::SearchHistoryBucket,
        server_urls::ServerUrlsBucket,
        streams::StreamsBucket,
    },
};

#[derive(Model, Clone)]
#[model(TvEnv)]
pub struct Stremio {
    pub ctx: Ctx,
    pub link: Link<LinkAuthKey>,
    pub going_on: ContinueWatchingPreview,
    /// The shows of the library with their episodes, for those that are still to come.
    pub calendar: Calendar,
    pub board: CatalogsWithExtra,
    pub search: CatalogsWithExtra,
    /// Everything of one genre.
    pub genre: CatalogsWithExtra,
    /// Titles while somebody types.
    pub ideas: LocalSearch,
    pub film: MetaDetails,
    pub player: Player,
}

static CORE: OnceLock<Runtime<TvEnv, Stremio>> = OnceLock::new();

pub fn started() -> bool {
    CORE.get().is_some()
}

/// Reads what the last time left and begins. `changed` hears what is new.
pub async fn start(changed: impl Fn(Vec<StremioField>) + Send + 'static) -> Result<(), EnvError> {
    if let Err(error) = TvEnv::migrate_storage_schema().await {
        tracing::warn!(error = error.message(), "what was kept couldn't be brought up to date");
    }
    let profile = kept::<Profile>(PROFILE_STORAGE_KEY).await.unwrap_or_default();
    let uid = profile.uid();
    let mut library = LibraryBucket::new(uid.clone(), vec![]);
    for key in [LIBRARY_STORAGE_KEY, LIBRARY_RECENT_STORAGE_KEY] {
        if let Some(part) = kept::<LibraryBucket>(key).await {
            library.merge_bucket(part);
        }
    }
    let streams = kept(STREAMS_STORAGE_KEY).await.unwrap_or_else(|| StreamsBucket::new(uid.clone()));
    let servers = kept(STREAMING_SERVER_URLS_STORAGE_KEY)
        .await
        .unwrap_or_else(|| ServerUrlsBucket::new::<TvEnv>(uid.clone()));
    let news = kept(NOTIFICATIONS_STORAGE_KEY)
        .await
        .unwrap_or_else(|| NotificationsBucket::new::<TvEnv>(uid.clone(), vec![]));
    let searches = kept(SEARCH_HISTORY_STORAGE_KEY)
        .await
        .unwrap_or_else(|| SearchHistoryBucket::new(uid.clone()));
    let dismissed = kept(DISMISSED_EVENTS_STORAGE_KEY)
        .await
        .unwrap_or_else(|| DismissedEventsBucket::new(uid.clone()));

    let (going_on, effects) = ContinueWatchingPreview::new(&library, &news);
    let effects = effects.into_iter().collect();
    let model = Stremio {
        ctx: Ctx::new(profile, library, streams, servers, news, searches, dismissed),
        link: Default::default(),
        going_on,
        calendar: Default::default(),
        board: Default::default(),
        search: Default::default(),
        genre: Default::default(),
        ideas: Default::default(),
        film: Default::default(),
        player: Default::default(),
    };
    let (runtime, mut events) = Runtime::new(model, effects, 1000);
    let _ = CORE.set(runtime);
    env::spawn(async move {
        while let Some(event) = events.next().await {
            let mut fields = Vec::new();
            let mut more = Some(event);
            // (Whatever has come meanwhile, at once: thirty rows arrive together.)
            while let Some(event) = more {
                match event {
                    RuntimeEvent::NewState(new) => {
                        for field in new {
                            if !fields.contains(&field) {
                                fields.push(field);
                            }
                        }
                    }
                    RuntimeEvent::CoreEvent(event) => said(&event),
                }
                more = events.try_recv().ok();
            }
            if !fields.is_empty() {
                changed(fields);
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
        }
    });
    sync();
    Ok(())
}

/// What was changed and watched elsewhere since, and whether new episodes are out.
pub fn sync() {
    if signed_in() {
        act(None, Action::Ctx(ActionCtx::PullUserFromAPI { token: None }));
        act(None, Action::Ctx(ActionCtx::PullAddonsFromAPI));
        act(None, Action::Ctx(ActionCtx::SyncLibraryWithAPI));
    }
    act(None, Action::Ctx(ActionCtx::PullNotifications));
}

fn said(event: &stremio_core::runtime::msg::Event) {
    use stremio_core::runtime::msg::Event;
    let token = |request: &AuthRequest| match request {
        AuthRequest::LoginWithToken { token } => Some(token.clone()),
        _ => None,
    };
    match event {
        Event::UserAuthenticated { auth_request } => crate::profiles::signed_in(token(auth_request).as_deref()),
        Event::UserLoggedOut { .. } => crate::profiles::signed_out(),
        Event::Error { source, .. } => {
            if let Event::UserAuthenticated { auth_request } = source.as_ref() {
                crate::profiles::not_signed_in(token(auth_request).as_deref());
            }
        }
        _ => {}
    }
    // (Only that something went wrong and what kind: the rest can hold names of films.)
    if let Event::Error { error, .. } = event {
        tracing::warn!(error = %serde_json::to_value(error).map(|e| e["type"].to_string()).unwrap_or_default(), "core");
    }
}

async fn kept<T: for<'de> serde::Deserialize<'de> + Send + 'static>(key: &str) -> Option<T> {
    TvEnv::get_storage::<T>(key).await.unwrap_or_else(|error| {
        tracing::warn!(key, error = error.message(), "couldn't be read; it starts empty");
        None
    })
}

pub fn read<T>(look: impl FnOnce(&Stremio) -> T) -> Option<T> {
    CORE.get()?.model().ok().map(|model| look(&model))
}

pub fn act(field: Option<StremioField>, action: Action) {
    if let Some(core) = CORE.get() {
        core.dispatch(RuntimeAction { field, action });
    }
}

pub fn signed_in() -> bool {
    read(|tv| tv.ctx.profile.auth.is_some()).unwrap_or(false)
}

pub fn load_home() {
    let all = Catalogs { r#type: None, extra: vec![] };
    act(Some(StremioField::Board), Action::Load(ActionLoad::CatalogsWithExtra(all)));
    load_rows(StremioField::Board, 5);
}

pub fn ask_upcoming() {
    act(Some(StremioField::Calendar), Action::Load(ActionLoad::Calendar(None)));
}

/// (All episodes of a hundred shows: they aren't kept once they have been looked through.)
pub fn forget_upcoming() {
    act(Some(StremioField::Calendar), Action::Unload);
}

/// The rows are asked for again the next time, not taken from before.
pub fn forget_home() {
    act(Some(StremioField::Board), Action::Unload);
}

/// All rows once more. (The core keeps one that didn't come as it is, whoever asks: so it has to forget them first.)
pub fn home_again() {
    forget_home();
    load_home();
    load_rows(StremioField::Board, 60);
}

pub fn load_rows(field: StremioField, to: usize) {
    act(Some(field), Action::CatalogsWithExtra(ActionCatalogsWithExtra::LoadRange(0..to)));
}

pub fn search(words: &str) {
    let words = Catalogs {
        r#type: None,
        extra: vec![ExtraValue { name: "search".into(), value: words.into() }],
    };
    act(Some(StremioField::Search), Action::Load(ActionLoad::CatalogsWithExtra(words)));
    load_rows(StremioField::Search, 30);
}

pub fn browse(genre: &str) {
    let what = Catalogs { r#type: None, extra: vec![ExtraValue { name: "genre".into(), value: genre.into() }] };
    act(Some(StremioField::Genre), Action::Load(ActionLoad::CatalogsWithExtra(what)));
    load_rows(StremioField::Genre, 30);
}

/// Titles that begin like that. (The list of them comes once, the first time.)
pub fn ideas(words: &str, most: usize) {
    if read(|tv| tv.ideas.latest_records.is_none()).unwrap_or(false) {
        act(Some(StremioField::Ideas), Action::Load(ActionLoad::LocalSearch));
    }
    act(Some(StremioField::Ideas), Action::Search(ActionSearch::Search { search_query: words.to_owned(), max_results: most }));
}

/// The page of a title begins anew.
pub fn forget_film() {
    act(Some(StremioField::Film), Action::Unload);
}

pub fn load_film(kind: &str, id: &str, video: Option<&str>) {
    act(
        Some(StremioField::Film),
        Action::Load(ActionLoad::MetaDetails(Film {
            meta_path: ResourcePath::without_extra(META_RESOURCE_NAME, kind, id),
            stream_path: video
                .map(|video| ResourcePath::without_extra(STREAM_RESOURCE_NAME, kind, video)),
            guess_stream: false,
        })),
    );
}

/// Everybody's sources for a video that isn't on yet. The answers are kept: the core asks for them again when it is.
pub async fn ask_early(kind: &str, video: &str) -> Vec<(ResourceRequest, Vec<Stream>)> {
    let path = ResourcePath::without_extra(STREAM_RESOURCE_NAME, kind, video);
    let requests: Vec<ResourceRequest> = read(|tv| AggrRequest::AllOfResource(path).plan(&tv.ctx.profile.addons).into_iter().map(|(_, request)| request).collect()).unwrap_or_default();
    let answers = requests.into_iter().map(|request| {
        let answer = env::early(|| TvEnv::addon_transport(&request.base).resource(&request.path));
        async move {
            match answer.await {
                Ok(ResourceResponse::Streams { streams }) => Some((request, streams)),
                _ => None,
            }
        }
    });
    futures::future::join_all(answers).await.into_iter().flatten().collect()
}

pub fn player(action: ActionPlayer) {
    act(Some(StremioField::Player), Action::Player(action));
}

pub fn ask_code() {
    act(Some(StremioField::Link), Action::Load(ActionLoad::Link));
}

pub fn ask_if_linked() {
    act(Some(StremioField::Link), Action::Link(ActionLink::ReadData));
}

pub fn sign_in(token: String) {
    act(None, Action::Ctx(ActionCtx::Authenticate(AuthRequest::LoginWithToken { token })));
}

pub fn set(settings: stremio_core::types::profile::Settings) {
    act(None, Action::Ctx(ActionCtx::UpdateSettings(settings)));
}

pub fn sign_out() {
    act(None, Action::Ctx(ActionCtx::Logout));
}

pub fn keep(item: MetaItemPreview, keep: bool) {
    let action = if keep { ActionCtx::AddToLibrary(item) } else { ActionCtx::RemoveFromLibrary(item.id) };
    act(None, Action::Ctx(action));
}

/// Seen, or not seen after all.
pub fn seen(item: MetaItemPreview, seen: bool) {
    let known = read(|tv| tv.ctx.library.items.contains_key(&item.id)).unwrap_or(false);
    let action = if known { ActionCtx::LibraryItemMarkAsWatched { id: item.id, is_watched: seen } } else { ActionCtx::MetaItemMarkAsWatched { meta_item: item, is_watched: seen } };
    act(None, Action::Ctx(action));
}

/// Out of what is being watched.
pub fn put_away(id: String) {
    act(None, Action::Ctx(ActionCtx::RewindLibraryItem(id.clone())));
    act(None, Action::Ctx(ActionCtx::DismissNotificationItem(id)));
}

pub fn part_seen(video: Video, seen: bool) {
    act(Some(StremioField::Film), Action::MetaDetails(ActionMetaDetails::MarkVideoAsWatched(video, seen)));
}

pub fn season_seen(season: u32, seen: bool) {
    act(Some(StremioField::Film), Action::MetaDetails(ActionMetaDetails::MarkSeasonAsWatched(season, seen)));
}

pub fn film_seen(seen: bool) {
    act(Some(StremioField::Film), Action::MetaDetails(ActionMetaDetails::MarkAsWatched(seen)));
}
