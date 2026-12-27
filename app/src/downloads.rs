use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use credential_store::{CredentialError, CredentialRef, CredentialStore, SecretKind, SecretValue};
use futures::StreamExt;
use reqwest::{Client, StatusCode, header};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model};
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, Semaphore, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadState {
    Queued,
    Resolving,
    Downloading,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadState {
    fn as_db(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Resolving => "resolving",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadSourceKind {
    DirectHttp,
    EmbeddedServer,
}

impl DownloadSourceKind {
    fn as_db(self) -> &'static str {
        match self {
            Self::DirectHttp => "direct-http",
            Self::EmbeddedServer => "embedded-server",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DownloadSource {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub kind: DownloadSourceKind,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DownloadJob {
    pub id: String,
    pub profile_id: String,
    pub title: String,
    pub filename: String,
    pub destination: PathBuf,
    pub state: DownloadState,
    pub source_kind: DownloadSourceKind,
    pub credential_ref: CredentialRef,
    pub bytes_downloaded: u64,
    pub bytes_total: Option<u64>,
    pub error_code: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub job_id: String,
    pub state: DownloadState,
    pub bytes_downloaded: u64,
    pub bytes_total: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DownloadError {
    #[error("This source can’t be downloaded.")]
    InvalidSource,
    #[error("The downloads folder can’t be used.")]
    InvalidDestination,
    #[error("Windows couldn’t keep the download’s address: {0}")]
    Credential(#[from] CredentialError),
    #[error("The list of downloads can’t be opened.")]
    Database,
    #[error("The connection was lost.")]
    Network,
    #[error("The link has expired.")]
    Gone,
    #[error("The file can’t be saved. The disk may be full.")]
    Filesystem,
    #[error("This download isn’t there any more.")]
    Missing,
}

/// What stands beside a download that stopped by itself.
fn trouble(code: Option<&str>) -> &'static str {
    match code {
        Some("gone" | "invalid-source" | "credential-unavailable") => {
            "The link has expired. Choose the source again on the title’s page."
        }
        Some("filesystem" | "invalid-destination") => {
            "The file couldn’t be saved. The disk may be full."
        }
        _ => "The connection was lost.",
    }
}

/// How fast each download goes, in bytes a second, for the words about the time that's left.
static PACES: LazyLock<std::sync::Mutex<HashMap<String, f64>>> = LazyLock::new(Default::default);

fn pace_of(job_id: &str) -> f64 {
    PACES
        .lock()
        .ok()
        .and_then(|paces| paces.get(job_id).copied())
        .unwrap_or_default()
}

/// Once a second: how fast it goes, and whether it's time to say where it is.
struct Pace {
    told: Instant,
    at: u64,
    rate: f64,
}

impl Pace {
    fn new(at: u64) -> Self {
        Self {
            told: Instant::now(),
            at,
            rate: 0.0,
        }
    }

    fn due(&mut self, job_id: &str, got: u64) -> bool {
        let past = self.told.elapsed().as_secs_f64();
        if past < 1.0 {
            return false;
        }
        let now = got.saturating_sub(self.at) as f64 / past;
        self.rate = if self.rate == 0.0 { now } else { self.rate * 0.8 + now * 0.2 };
        self.told = Instant::now();
        self.at = got;
        if let Ok(mut paces) = PACES.lock() {
            paces.insert(job_id.to_owned(), self.rate);
        }
        true
    }
}

struct ActiveDownload {
    cancellation: CancellationToken,
    task: JoinHandle<()>,
}

#[derive(Clone)]
pub struct DownloadManager {
    credentials: Arc<dyn CredentialStore>,
    client: Client,
    permits: Arc<Semaphore>,
    active: Arc<Mutex<HashMap<String, ActiveDownload>>>,
    progress: watch::Sender<Option<DownloadProgress>>,
    bandwidth_limit: Arc<AtomicU64>,
    bandwidth_gate: Arc<Mutex<std::time::Instant>>,
}

/// How many are on their way or wait for their turn.
static GOING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn going_on() -> bool {
    GOING.load(Ordering::Relaxed) > 0
}

/// Counts for as long as it lives, however the task ends.
struct Going;

impl Going {
    fn new() -> Self {
        GOING.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        GOING.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn list_jobs(profile_id: &str) -> Result<Vec<DownloadJob>, DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    let mut rows = conn
        .query(
            "SELECT id, profile_id, title, filename, destination, state, source_kind,
                    credential_ref, bytes_downloaded, bytes_total, error_code, created_at, updated_at
             FROM download_jobs WHERE profile_id = ? ORDER BY created_at DESC, rowid DESC",
            [profile_id],
        )
        .await
        .map_err(|_| DownloadError::Database)?;
    let mut jobs = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| DownloadError::Database)? {
        jobs.push(job_from_row(&row)?);
    }
    Ok(jobs)
}

pub async fn job(job_id: &str) -> Result<DownloadJob, DownloadError> {
    load_job(job_id).await
}

pub fn setup_ui_callbacks(
    ui: &crate::MainWindow,
    manager: Arc<DownloadManager>,
    playback: Option<crate::mpv_integration::NativePlaybackBridge>,
    navigation: crate::NavigationController,
) {
    let refresh = |ui: &crate::MainWindow| {
        ui.set_downloads_loading(true);
        tokio::spawn(project_active_profile(ui.as_weak()));
    };
    refresh(ui);
    ui.on_downloads_refresh({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_downloads_loading(true);
            }
            tokio::spawn(project_active_profile(weak.clone()));
        }
    });
    ui.on_downloads_pause({
        let manager = manager.clone();
        let weak = ui.as_weak();
        move |job_id| {
            let manager = manager.clone();
            let weak = weak.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                if let Err(error) = manager.pause(&job_id).await {
                    set_downloads_error(&weak, error.to_string());
                }
                project_active_profile(weak).await;
            });
        }
    });
    ui.on_downloads_resume({
        let manager = manager.clone();
        let weak = ui.as_weak();
        move |job_id| {
            let manager = manager.clone();
            let weak = weak.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                if let Err(error) = manager.resume(&job_id).await {
                    set_downloads_error(&weak, error.to_string());
                }
                project_active_profile(weak).await;
            });
        }
    });
    ui.on_downloads_cancel({
        let manager = manager.clone();
        let weak = ui.as_weak();
        move |job_id| {
            let manager = manager.clone();
            let weak = weak.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                if let Err(error) = manager.cancel(&job_id).await {
                    set_downloads_error(&weak, error.to_string());
                }
                project_active_profile(weak).await;
            });
        }
    });
    ui.on_downloads_remove({
        let manager = manager.clone();
        let weak = ui.as_weak();
        move |job_id| {
            let manager = manager.clone();
            let weak = weak.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                if let Err(error) = manager.remove(&job_id).await {
                    tracing::warn!(%error, "a download couldn't be deleted");
                    let _ = weak.upgrade_in_event_loop(|ui| {
                        ui.set_notice("The file can’t be deleted. It may be open.".into());
                    });
                }
                project_active_profile(weak).await;
            });
        }
    });
    ui.on_downloads_reveal({
        let weak = ui.as_weak();
        move |job_id| {
            let weak = weak.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                match job(&job_id).await {
                    Ok(job) => {
                        // (Windows takes its time opening the folder.)
                        let shown = tokio::task::spawn_blocking(move || {
                            crate::file_dialog::show(&job.destination)
                        });
                        if let Ok(Err(error)) = shown.await {
                            set_downloads_error(&weak, error.to_string());
                        }
                    }
                    Err(error) => {
                        set_downloads_error(&weak, error.to_string());
                    }
                }
            });
        }
    });
    let playback_for_jobs = playback.clone();
    ui.on_downloads_play({
        let weak = ui.as_weak();
        move |job_id| {
            let weak = weak.clone();
            let playback = playback_for_jobs.clone();
            let navigation = navigation.clone();
            let job_id = job_id.to_string();
            tokio::spawn(async move {
                match job(&job_id).await {
                    Ok(job) if job.state == DownloadState::Completed => {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let (Some(ui), Some(playback)) = (weak.upgrade(), playback) {
                                playback.play_local_file(
                                    &ui,
                                    &navigation,
                                    &job.destination,
                                    &job.title,
                                );
                            }
                        });
                    }
                    Ok(_) => {}
                    Err(error) => {
                        set_downloads_error(&weak, error.to_string());
                    }
                }
            });
        }
    });
    if let Some(playback) = playback {
        ui.on_player_download_video({
            let manager = manager.clone();
            let playback = playback.clone();
            let weak = ui.as_weak();
            move || {
                let Some(source_url) = playback.current_source() else {
                    return;
                };
                let title = weak
                    .upgrade()
                    .map(|ui| ui.get_player_title().to_string())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| "Stremio download".to_owned());
                enqueue_player_source(
                    manager.clone(),
                    weak.clone(),
                    source_url,
                    title,
                    DownloadSourceKind::DirectHttp,
                    None,
                    weak.upgrade()
                        .map(|ui| match ui.get_player_active_video_id() {
                            id if id.is_empty() => ui.get_detail_id().to_string(),
                            id => id.to_string(),
                        })
                        .filter(|id| !id.is_empty()),
                );
            }
        });
        ui.on_player_download_subs({
            let manager = manager.clone();
            let playback = playback.clone();
            let weak = ui.as_weak();
            move || {
                let Some(source_url) = playback.current_external_subtitle() else {
                    return;
                };
                let title = weak
                    .upgrade()
                    .map(|ui| ui.get_player_title().to_string())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| "Stremio subtitles".to_owned());
                enqueue_player_source(
                    manager.clone(),
                    weak.clone(),
                    source_url,
                    title,
                    DownloadSourceKind::DirectHttp,
                    Some("srt"),
                    None,
                );
            }
        });
    }
}

fn enqueue_player_source(
    manager: Arc<DownloadManager>,
    ui_weak: slint::Weak<crate::MainWindow>,
    source_url: String,
    title: String,
    kind: DownloadSourceKind,
    forced_extension: Option<&'static str>,
    video: Option<String>,
) {
    tokio::spawn(async move {
        let result = async {
            let profile_id = crate::profiles::active_profile_id()
                .await
                .map_err(|_| DownloadError::Database)?;
            let extension = forced_extension
                .map(ToOwned::to_owned)
                .or_else(|| {
                    url::Url::parse(&source_url).ok().and_then(|url| {
                        Path::new(url.path())
                            .extension()
                            .and_then(|value| value.to_str())
                            .filter(|value| value.len() <= 8)
                            .map(ToOwned::to_owned)
                    })
                })
                .unwrap_or_else(|| "mp4".to_owned());
            let job = manager
                .enqueue(
                    profile_id.as_str(),
                    &title,
                    &format!("{title}.{extension}"),
                    crate::paths::get().downloads(),
                    DownloadSource {
                        url: source_url,
                        headers: Vec::new(),
                        kind,
                    },
                )
                .await?;
            if let Some(video) = video {
                crate::season_downloads::remember(job.id, video).await;
            }
            Ok::<(), DownloadError>(())
        }
        .await;
        let _ = ui_weak.upgrade_in_event_loop(move |ui| match result {
            Ok(()) => crate::callbacks::good_news(&ui, "Downloading. It’s in Downloads."),
            Err(error) => ui.set_notice(error.to_string().into()),
        });
        project_active_profile(ui_weak).await;
    });
}

fn set_downloads_error(ui_weak: &slint::Weak<crate::MainWindow>, message: String) {
    let weak = ui_weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_downloads_error(message.into());
        }
    });
}

pub async fn project_active_profile(ui_weak: slint::Weak<crate::MainWindow>) {
    let result = async {
        let profile_id = crate::profiles::active_profile_id()
            .await
            .map_err(|_| DownloadError::Database)?;
        list_jobs(profile_id.as_str()).await
    }
    .await;
    if let Ok(jobs) = &result {
        let videos = crate::season_downloads::videos().await;
        crate::offline::set_files(
            jobs.iter()
                .filter(|job| job.state == DownloadState::Completed && job.destination.is_file())
                .filter_map(|job| Some((videos.get(&job.id)?.clone(), job.destination.clone())))
                .collect(),
        );
    }
    let (items, error) = match result {
        Ok(jobs) => (in_order(jobs).into_iter().map(shown).collect::<Vec<_>>(), None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let _ = ui_weak.upgrade_in_event_loop(move |ui| {
        // The rows stay, and only what changed in them does: a new list every second
        // would take the button away that is just being pressed.
        let list = ui.get_download_items();
        let same = list.row_count() == items.len()
            && list.iter().zip(&items).all(|(old, new)| old.id == new.id);
        if same {
            for (row, item) in items.into_iter().enumerate() {
                if list.row_data(row).as_ref() != Some(&item) {
                    list.set_row_data(row, item);
                }
            }
        } else {
            ui.set_download_items(slint::ModelRc::new(slint::VecModel::from(items)));
        }
        ui.set_downloads_error(error.unwrap_or_default().into());
        ui.set_downloads_loading(false);
        crate::season_downloads::show(&ui);
        crate::offline::show(&ui);
    });
}

/// "Name S1E3 - Episode": the season it's of, and which one.
fn episode_of(title: &str) -> Option<(&str, u32)> {
    let end = title.find(" - ").unwrap_or(title.len());
    let (season, number) = title[..end].rsplit_once('E')?;
    let digits = season.rsplit_once(" S")?.1;
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())).then_some((season, number.parse().ok()?))
}

/// The newest first, but a season's episodes one after the other.
fn in_order(mut jobs: Vec<DownloadJob>) -> Vec<DownloadJob> {
    jobs.chunk_by_mut(|one, next| matches!((episode_of(&one.title), episode_of(&next.title)), (Some((a, _)), Some((b, _))) if a == b))
        .for_each(|season| season.sort_by_key(|job| episode_of(&job.title).map(|(_, number)| number)));
    jobs
}

#[test]
fn episodes_are_known_by_their_title() {
    assert_eq!(episode_of("Harbor House S1E12 - Fog"), Some(("Harbor House S1", 12)));
    assert_eq!(episode_of("Eleven S2E3"), Some(("Eleven S2", 3)));
    assert_eq!(episode_of("The END - S1E2"), None);
    assert_eq!(episode_of("Dune: Part Two"), None);
}

/// A download as its row shows it.
fn shown(job: DownloadJob) -> crate::DownloadItem {
    use DownloadState::{Cancelled, Completed, Downloading, Failed, Paused, Queued, Resolving};
    let running = matches!(job.state, Queued | Resolving | Downloading);
    let there = job.state == Completed && job.destination.is_file();
    let part = match job.bytes_total.filter(|total| *total > 0) {
        Some(total) => format!("{} of {}", size(job.bytes_downloaded), size(total)),
        None if job.bytes_downloaded > 0 => size(job.bytes_downloaded),
        None => String::new(),
    };
    let after = |word: &str| {
        if part.is_empty() { word.to_owned() } else { format!("{word} · {part}") }
    };
    let status = match job.state {
        Queued => "Waiting…".to_owned(),
        Resolving => "Starting…".to_owned(),
        Downloading => {
            let left = job
                .bytes_total
                .and_then(|total| left(total.saturating_sub(job.bytes_downloaded), pace_of(&job.id)));
            match left {
                Some(left) => format!("{part} · {left}"),
                None => part,
            }
        }
        Paused => after("Paused"),
        Cancelled => after("Stopped"),
        Completed if there => size(job.bytes_downloaded),
        Completed => "The file was moved or deleted.".to_owned(),
        Failed => trouble(job.error_code.as_deref()).to_owned(),
    };
    crate::DownloadItem {
        subtitles: job
            .destination
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| matches!(extension, "srt" | "vtt" | "ass" | "ssa" | "sub")),
        id: job.id.into(),
        title: job.title.into(),
        status: status.into(),
        progress: job
            .bytes_total
            .filter(|total| *total > 0)
            .map_or(0.0, |total| (job.bytes_downloaded as f64 / total as f64) as f32)
            .clamp(0.0, 1.0),
        running,
        finished: job.state == Completed,
        can_play: there,
    }
}

/// "4.7 GB", in the thousands that a Mac counts in.
fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else if megabytes >= 10.0 {
        format!("{megabytes:.0} MB")
    } else {
        format!("{megabytes:.1} MB")
    }
}

/// How long the rest takes, in words; nothing while that isn't known.
fn left(bytes: u64, pace: f64) -> Option<String> {
    if pace < 1.0 {
        return None;
    }
    let minutes = (bytes as f64 / pace / 60.0).ceil() as u64;
    Some(match minutes {
        0 | 1 => "less than a minute left".to_owned(),
        2..=59 => format!("{minutes} minutes left"),
        60..=119 => format!("1 hour, {} minutes left", minutes - 60),
        120..=2880 => format!("{} hours left", (minutes + 30) / 60),
        _ => return None,
    })
}

/// Takes a file away as a person would: it goes to the Recycle Bin, where it can be had back.
#[cfg(windows)]
fn to_bin(file: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    // The list of files ends with an empty name.
    let names: Vec<u16> = file.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut deed: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    deed.wFunc = FO_DELETE;
    deed.pFrom = names.as_ptr();
    deed.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
    let answer = unsafe { SHFileOperationW(&mut deed) };
    if answer != 0 || deed.fAnyOperationsAborted != 0 {
        return Err(std::io::Error::other(format!("the shell answered {answer}")));
    }
    Ok(())
}

#[cfg(not(windows))]
fn to_bin(file: &Path) -> std::io::Result<()> {
    std::fs::remove_file(file)
}

impl DownloadManager {
    pub fn new(credentials: Arc<dyn CredentialStore>, concurrency: usize) -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // Between two pieces, not for the whole: a film takes longer than any limit here.
            .read_timeout(Duration::from_secs(60))
            .user_agent("Stremio-Native/1")
            .build()
            .unwrap_or_default();
        let (progress, _) = watch::channel(None);
        Self {
            credentials,
            client,
            permits: Arc::new(Semaphore::new(concurrency.max(1))),
            active: Arc::new(Mutex::new(HashMap::new())),
            progress,
            bandwidth_limit: Arc::new(AtomicU64::new(0)),
            bandwidth_gate: Arc::new(Mutex::new(std::time::Instant::now())),
        }
    }

    pub fn set_bandwidth_limit(&self, bytes_per_second: Option<u64>) {
        self.bandwidth_limit
            .store(bytes_per_second.unwrap_or_default(), Ordering::Release);
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<DownloadProgress>> {
        self.progress.subscribe()
    }

    pub async fn resume_profile(&self, profile_id: &str) -> Result<(), DownloadError> {
        for mut job in list_jobs(profile_id).await? {
            if matches!(
                job.state,
                DownloadState::Queued | DownloadState::Resolving | DownloadState::Downloading
            ) {
                job.state = DownloadState::Queued;
                update_state(&job.id, DownloadState::Queued, None).await?;
                self.start(job).await;
            }
        }
        Ok(())
    }

    pub async fn pause_profile(&self, profile_id: &str) -> Result<(), DownloadError> {
        for job in list_jobs(profile_id).await? {
            if matches!(
                job.state,
                DownloadState::Queued | DownloadState::Resolving | DownloadState::Downloading
            ) {
                self.pause(&job.id).await?;
            }
        }
        Ok(())
    }

    pub async fn enqueue(
        &self,
        profile_id: &str,
        title: &str,
        suggested_filename: &str,
        destination_dir: &Path,
        source: DownloadSource,
    ) -> Result<DownloadJob, DownloadError> {
        let url = url::Url::parse(&source.url).map_err(|_| DownloadError::InvalidSource)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(DownloadError::InvalidSource);
        }
        if !destination_dir.is_absolute() {
            return Err(DownloadError::InvalidDestination);
        }
        tokio::fs::create_dir_all(destination_dir)
            .await
            .map_err(|_| DownloadError::Filesystem)?;
        let filename = sanitize_filename(suggested_filename);
        // (Two versions of a film have the same name, also while neither is there yet.)
        let destination = collision_safe_path(destination_dir, &filename, &taken().await?).await;
        let id = uuid::Uuid::new_v4().to_string();
        let credential_ref = CredentialRef::new(format!("download-source/{id}"))?;
        let source_json = serde_json::to_vec(&source).map_err(|_| DownloadError::InvalidSource)?;
        self.credentials
            .put(
                &credential_ref,
                SecretKind::DownloadSource,
                SecretValue::new(source_json),
            )
            .await?;
        let now = chrono::Utc::now().timestamp();
        let job = DownloadJob {
            id,
            profile_id: profile_id.to_owned(),
            title: title.trim().chars().take(240).collect(),
            filename,
            destination,
            state: DownloadState::Queued,
            source_kind: source.kind,
            credential_ref,
            bytes_downloaded: 0,
            bytes_total: None,
            error_code: None,
            created_at: now,
            updated_at: now,
        };
        if let Err(error) = persist_new_job(&job).await {
            let _ = self.credentials.delete(&job.credential_ref).await;
            return Err(error);
        }
        self.start(job.clone()).await;
        Ok(job)
    }

    pub async fn pause(&self, job_id: &str) -> Result<(), DownloadError> {
        self.stop(job_id).await;
        update_state(job_id, DownloadState::Paused, None).await
    }

    pub async fn resume(&self, job_id: &str) -> Result<(), DownloadError> {
        let mut job = load_job(job_id).await?;
        if job.state == DownloadState::Completed {
            return Ok(());
        }
        job.state = DownloadState::Queued;
        update_state(job_id, DownloadState::Queued, None).await?;
        self.start(job).await;
        Ok(())
    }

    pub async fn cancel(&self, job_id: &str) -> Result<(), DownloadError> {
        self.stop(job_id).await;
        update_state(job_id, DownloadState::Cancelled, None).await
    }

    /// Takes a download off the list, and its file with it.
    pub async fn remove(&self, job_id: &str) -> Result<(), DownloadError> {
        self.stop(job_id).await;
        let job = load_job(job_id).await?;
        // Only what lies in the app's own folder. (The list can come out of a backup.)
        if job.destination.starts_with(crate::paths::get().downloads()) {
            let _ = tokio::fs::remove_file(part_path(&job.destination)).await;
            if job.state == DownloadState::Completed && job.destination.is_file() {
                let file = job.destination.clone();
                tokio::task::spawn_blocking(move || to_bin(&file))
                    .await
                    .map_err(|_| DownloadError::Filesystem)?
                    .map_err(|error| {
                        tracing::warn!(%error, "the file stays");
                        DownloadError::Filesystem
                    })?;
            }
        }
        let _ = self.credentials.delete(&job.credential_ref).await;
        let conn = crate::db::get_conn()
            .await
            .map_err(|_| DownloadError::Database)?;
        conn.execute("DELETE FROM download_jobs WHERE id = ?", [job_id])
            .await
            .map_err(|_| DownloadError::Database)?;
        Ok(())
    }

    async fn stop(&self, job_id: &str) {
        let active = self.active.lock().await.remove(job_id);
        if let Some(active) = active {
            active.cancellation.cancel();
            let _ = active.task.await;
        }
        if let Ok(mut paces) = PACES.lock() {
            paces.remove(job_id);
        }
    }

    async fn start(&self, job: DownloadJob) {
        // (Held until it's on the list: one that ends at once would be put there after its end.)
        let mut active = self.active.lock().await;
        if active.contains_key(&job.id) {
            return;
        }
        let cancellation = CancellationToken::new();
        let task_cancellation = cancellation.clone();
        let manager = self.clone();
        let job_id = job.id.clone();
        let going = Going::new();
        let task = tokio::spawn(async move {
            let _going = going;
            let result = manager.run_job(&job, task_cancellation.clone()).await;
            if task_cancellation.is_cancelled() {
                return;
            }
            if let Err(error) = result {
                let code = error_code(&error);
                let _ = update_state(&job.id, DownloadState::Failed, Some(code)).await;
                manager.tell(&job, DownloadState::Failed, job.bytes_downloaded, job.bytes_total);
            }
            manager.active.lock().await.remove(&job.id);
        });
        active.insert(job_id, ActiveDownload { cancellation, task });
    }

    /// Goes on until the file is there, it's stopped, or it's clear that it won't work.
    async fn run_job(
        &self,
        job: &DownloadJob,
        stop: CancellationToken,
    ) -> Result<(), DownloadError> {
        let _permit = tokio::select! {
            permit = self.permits.acquire() => permit.map_err(|_| DownloadError::Network)?,
            () = stop.cancelled() => return Ok(()),
        };
        update_state(&job.id, DownloadState::Resolving, None).await?;
        self.tell(job, DownloadState::Resolving, job.bytes_downloaded, job.bytes_total);
        let secret = self.credentials.get(&job.credential_ref).await?;
        let source: DownloadSource =
            serde_json::from_slice(secret.expose()).map_err(|_| DownloadError::InvalidSource)?;
        let part = part_path(&job.destination);
        let mut tries = 0_u32;
        let (bytes, extension) = loop {
            let before = length_of(&part).await;
            match self.fetch(job, &source, &part, &stop).await {
                Ok(Some(done)) => break done,
                Ok(None) => return Ok(()),
                Err(DownloadError::Network) => {
                    // A connection that comes and goes is no reason to give up on a big film.
                    if length_of(&part).await > before {
                        tries = 0;
                    }
                    tries += 1;
                    if tries > 6 {
                        return Err(DownloadError::Network);
                    }
                    tracing::info!(tries, "a download lost its connection");
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(1 << tries.min(5))) => {}
                        () = stop.cancelled() => return Ok(()),
                    }
                }
                Err(error) => return Err(error),
            }
        };
        let destination = match extension {
            Some(extension) => {
                let named = job.destination.with_extension(extension);
                match (named.parent(), named.file_name().and_then(|name| name.to_str())) {
                    (Some(folder), Some(name)) => {
                        collision_safe_path(folder, name, &taken().await?).await
                    }
                    _ => job.destination.clone(),
                }
            }
            None => job.destination.clone(),
        };
        tokio::fs::rename(&part, &destination)
            .await
            .map_err(|_| DownloadError::Filesystem)?;
        if destination != job.destination {
            rename_job(&job.id, &destination).await?;
        }
        update_progress(&job.id, DownloadState::Completed, bytes, Some(bytes)).await?;
        let _ = self.credentials.delete(&job.credential_ref).await;
        if let Ok(mut paces) = PACES.lock() {
            paces.remove(&job.id);
        }
        self.tell(job, DownloadState::Completed, bytes, Some(bytes));
        Ok(())
    }

    fn tell(&self, job: &DownloadJob, state: DownloadState, bytes: u64, total: Option<u64>) {
        let _ = self.progress.send(Some(DownloadProgress {
            job_id: job.id.clone(),
            state,
            bytes_downloaded: bytes,
            bytes_total: total,
        }));
    }

    /// One connection's worth of it, from where the last one ended. Gives the size and,
    /// when the name has the wrong one, the file's extension; nothing if it was stopped.
    async fn fetch(
        &self,
        job: &DownloadJob,
        source: &DownloadSource,
        part: &Path,
        stop: &CancellationToken,
    ) -> Result<Option<(u64, Option<&'static str>)>, DownloadError> {
        let had = length_of(part).await;
        let mut request = self.client.get(&source.url);
        for (name, value) in &source.headers {
            request = request.header(name, value);
        }
        if had > 0 {
            request = request.header(header::RANGE, format!("bytes={had}-"));
        }
        let response = tokio::select! {
            response = request.send() => response.map_err(|_| DownloadError::Network)?,
            () = stop.cancelled() => return Ok(None),
        };
        let status = response.status();
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            // All of it was here already, or there's another file behind the address now.
            let whole = response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|range| range.to_str().ok()?.rsplit('/').next()?.parse().ok());
            if whole == Some(had) {
                return Ok(Some((had, None)));
            }
            let _ = tokio::fs::remove_file(part).await;
            return Err(DownloadError::Network);
        }
        if matches!(status.as_u16(), 401 | 403 | 404 | 410) || is_a_page(&response) {
            return Err(DownloadError::Gone);
        }
        if !status.is_success() {
            return Err(DownloadError::Network);
        }
        let extension = better_extension(&response, &job.destination);
        // A server that can't go on in the middle gives it from the start again.
        let goes_on = had > 0 && status == StatusCode::PARTIAL_CONTENT;
        let mut got = if goes_on { had } else { 0 };
        let total = response
            .content_length()
            .map(|rest| rest.saturating_add(got));
        note(&job.id, got, total).await;
        self.tell(job, DownloadState::Downloading, got, total);
        let file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(goes_on)
            .truncate(!goes_on)
            .open(part)
            .await
            .map_err(|_| DownloadError::Filesystem)?;
        // (A megabyte at a time: the pieces that come in are small, and a film has a million.)
        let mut file = tokio::io::BufWriter::with_capacity(1 << 20, file);
        let mut stream = response.bytes_stream();
        let mut pace = Pace::new(got);
        let ended = loop {
            let piece = tokio::select! {
                piece = stream.next() => piece,
                () = stop.cancelled() => break Ok(false),
            };
            let piece = match piece {
                Some(Ok(piece)) => piece,
                Some(Err(_)) => break Err(DownloadError::Network),
                None => break Ok(true),
            };
            self.throttle(piece.len() as u64).await;
            if file.write_all(&piece).await.is_err() {
                break Err(DownloadError::Filesystem);
            }
            got = got.saturating_add(piece.len() as u64);
            if pace.due(&job.id, got) {
                note(&job.id, got, total).await;
                self.tell(job, DownloadState::Downloading, got, total);
            }
        };
        let saved = file.flush().await;
        note(&job.id, got, total).await;
        match ended {
            Ok(true) if saved.is_err() => Err(DownloadError::Filesystem),
            // It ended too early.
            Ok(true) if total.is_some_and(|total| got < total) => Err(DownloadError::Network),
            Ok(true) => Ok(Some((got, extension))),
            Ok(false) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn throttle(&self, bytes: u64) {
        let limit = self.bandwidth_limit.load(Ordering::Acquire);
        if limit == 0 || bytes == 0 {
            return;
        }
        let duration = Duration::from_secs_f64(bytes as f64 / limit as f64);
        let sleep_until = {
            let mut next = self.bandwidth_gate.lock().await;
            let now = std::time::Instant::now();
            let start = (*next).max(now);
            *next = start + duration;
            start
        };
        tokio::time::sleep_until(tokio::time::Instant::from_std(sleep_until)).await;
    }
}

async fn length_of(file: &Path) -> u64 {
    tokio::fs::metadata(file)
        .await
        .map(|about| about.len())
        .unwrap_or_default()
}

/// A web page or a message where a film should be.
fn is_a_page(response: &reqwest::Response) -> bool {
    kind(response).is_some_and(|kind| kind == "text/html" || kind == "application/json")
}

fn kind(response: &reqwest::Response) -> Option<String> {
    let kind = response.headers().get(header::CONTENT_TYPE)?.to_str().ok()?;
    Some(kind.split(';').next()?.trim().to_ascii_lowercase())
}

/// The extension that the file should have had, when the address on the title's page didn't
/// say it and the one that it led to does.
fn better_extension(response: &reqwest::Response, destination: &Path) -> Option<&'static str> {
    const FILMS: [&str; 10] = [
        "mkv", "mp4", "avi", "webm", "mov", "m4v", "ts", "m2ts", "mpg", "wmv",
    ];
    let has = destination.extension()?.to_str()?.to_ascii_lowercase();
    if !FILMS.contains(&has.as_str()) {
        return None;
    }
    let named = |name: &str| {
        let extension = Path::new(name.trim_matches('"')).extension()?.to_str()?;
        FILMS
            .into_iter()
            .find(|film| extension.eq_ignore_ascii_case(film))
    };
    let from_name = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            let name = value.split("filename=").nth(1)?;
            named(name.split(';').next()?.trim())
        });
    let from_address = || named(response.url().path());
    let from_kind = || match kind(response)?.as_str() {
        "video/x-matroska" => Some("mkv"),
        "video/webm" => Some("webm"),
        "video/x-msvideo" => Some("avi"),
        _ => None,
    };
    from_name
        .or_else(from_address)
        .or_else(from_kind)
        .filter(|extension| *extension != has)
}

async fn rename_job(job_id: &str, destination: &Path) -> Result<(), DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    conn.execute(
        "UPDATE download_jobs SET filename = ?, destination = ? WHERE id = ?",
        (
            destination
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default(),
            destination.to_string_lossy().as_ref(),
            job_id,
        ),
    )
    .await
    .map_err(|_| DownloadError::Database)?;
    Ok(())
}

async fn persist_new_job(job: &DownloadJob) -> Result<(), DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    conn.execute(
        "INSERT INTO download_jobs(
            id, profile_id, title, filename, destination, state, source_kind,
            credential_ref, bytes_downloaded, bytes_total, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        (
            job.id.as_str(),
            job.profile_id.as_str(),
            job.title.as_str(),
            job.filename.as_str(),
            job.destination.to_string_lossy().as_ref(),
            job.state.as_db(),
            job.source_kind.as_db(),
            job.credential_ref.expose_id(),
            job.bytes_downloaded as i64,
            job.bytes_total.map(|value| value as i64),
            job.created_at,
            job.updated_at,
        ),
    )
    .await
    .map_err(|_| DownloadError::Database)?;
    Ok(())
}

async fn load_job(job_id: &str) -> Result<DownloadJob, DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    let mut rows = conn
        .query(
            "SELECT id, profile_id, title, filename, destination, state, source_kind,
                    credential_ref, bytes_downloaded, bytes_total, error_code, created_at, updated_at
             FROM download_jobs WHERE id = ?",
            [job_id],
        )
        .await
        .map_err(|_| DownloadError::Database)?;
    let row = rows
        .next()
        .await
        .map_err(|_| DownloadError::Database)?
        .ok_or(DownloadError::Missing)?;
    job_from_row(&row)
}

fn job_from_row(row: &turso::Row) -> Result<DownloadJob, DownloadError> {
    Ok(DownloadJob {
        id: row.get(0).map_err(|_| DownloadError::Database)?,
        profile_id: row.get(1).map_err(|_| DownloadError::Database)?,
        title: row.get(2).map_err(|_| DownloadError::Database)?,
        filename: row.get(3).map_err(|_| DownloadError::Database)?,
        destination: PathBuf::from(row.get::<String>(4).map_err(|_| DownloadError::Database)?),
        state: parse_state(&row.get::<String>(5).map_err(|_| DownloadError::Database)?),
        source_kind: parse_source_kind(&row.get::<String>(6).map_err(|_| DownloadError::Database)?),
        credential_ref: CredentialRef::new(
            row.get::<String>(7).map_err(|_| DownloadError::Database)?,
        )?,
        bytes_downloaded: row
            .get::<i64>(8)
            .map_err(|_| DownloadError::Database)?
            .max(0) as u64,
        bytes_total: row
            .get::<Option<i64>>(9)
            .map_err(|_| DownloadError::Database)?
            .map(|value| value.max(0) as u64),
        error_code: row.get(10).map_err(|_| DownloadError::Database)?,
        created_at: row.get(11).map_err(|_| DownloadError::Database)?,
        updated_at: row.get(12).map_err(|_| DownloadError::Database)?,
    })
}

async fn update_state(
    job_id: &str,
    state: DownloadState,
    error_code: Option<&str>,
) -> Result<(), DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    conn.execute(
        "UPDATE download_jobs SET state = ?, error_code = ?, updated_at = ? WHERE id = ?",
        (
            state.as_db(),
            error_code,
            chrono::Utc::now().timestamp(),
            job_id,
        ),
    )
    .await
    .map_err(|_| DownloadError::Database)?;
    Ok(())
}

async fn update_progress(
    job_id: &str,
    state: DownloadState,
    downloaded: u64,
    total: Option<u64>,
) -> Result<(), DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    let completed_at = (state == DownloadState::Completed).then(|| chrono::Utc::now().timestamp());
    conn.execute(
        "UPDATE download_jobs
         SET state = ?, bytes_downloaded = ?, bytes_total = ?, error_code = NULL,
             updated_at = ?, completed_at = ? WHERE id = ?",
        (
            state.as_db(),
            downloaded as i64,
            total.map(|value| value as i64),
            chrono::Utc::now().timestamp(),
            completed_at,
            job_id,
        ),
    )
    .await
    .map_err(|_| DownloadError::Database)?;
    Ok(())
}

/// Where it is now. (Not being able to write that down is no reason to stop a download.)
async fn note(job_id: &str, got: u64, total: Option<u64>) {
    if let Err(error) = update_progress(job_id, DownloadState::Downloading, got, total).await {
        tracing::debug!(%error, "a download's place wasn't noted");
    }
}

fn parse_state(value: &str) -> DownloadState {
    match value {
        "resolving" => DownloadState::Resolving,
        "downloading" => DownloadState::Downloading,
        "paused" => DownloadState::Paused,
        "completed" => DownloadState::Completed,
        "failed" => DownloadState::Failed,
        "cancelled" => DownloadState::Cancelled,
        _ => DownloadState::Queued,
    }
}

fn parse_source_kind(value: &str) -> DownloadSourceKind {
    match value {
        "embedded-server" => DownloadSourceKind::EmbeddedServer,
        _ => DownloadSourceKind::DirectHttp,
    }
}

fn sanitize_filename(value: &str) -> String {
    let sanitized = value
        .trim()
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .take(180)
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_owned();
    if sanitized.is_empty() {
        "video.mp4".to_owned()
    } else {
        sanitized
    }
}

/// The files that the list speaks of, there already or not.
async fn taken() -> Result<Vec<String>, DownloadError> {
    let conn = crate::db::get_conn()
        .await
        .map_err(|_| DownloadError::Database)?;
    let mut rows = conn
        .query("SELECT destination FROM download_jobs", ())
        .await
        .map_err(|_| DownloadError::Database)?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().await.map_err(|_| DownloadError::Database)? {
        let name: String = row.get(0).map_err(|_| DownloadError::Database)?;
        names.push(name.to_lowercase());
    }
    Ok(names)
}

async fn collision_safe_path(directory: &Path, filename: &str, taken: &[String]) -> PathBuf {
    let free = async |path: &Path| {
        !taken.contains(&path.to_string_lossy().to_lowercase())
            && !tokio::fs::try_exists(path).await.unwrap_or(true)
    };
    let path = directory.join(filename);
    if free(&path).await {
        return path;
    }
    let name = Path::new(filename)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("video");
    let extension = Path::new(filename)
        .extension()
        .and_then(|value| value.to_str());
    for suffix in 2..=10_000 {
        let candidate = match extension {
            Some(extension) => directory.join(format!("{name} ({suffix}).{extension}")),
            None => directory.join(format!("{name} ({suffix})")),
        };
        if free(&candidate).await {
            return candidate;
        }
    }
    directory.join(format!("{}-{filename}", uuid::Uuid::new_v4()))
}

fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("video")
        .to_owned();
    name.push_str(".part");
    destination.with_file_name(name)
}

fn error_code(error: &DownloadError) -> &'static str {
    match error {
        DownloadError::InvalidSource => "invalid-source",
        DownloadError::InvalidDestination => "invalid-destination",
        DownloadError::Credential(_) => "credential-unavailable",
        DownloadError::Database => "database",
        DownloadError::Network => "network",
        DownloadError::Gone => "gone",
        DownloadError::Filesystem => "filesystem",
        DownloadError::Missing => "missing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_are_sanitized_without_losing_extensions() {
        assert_eq!(sanitize_filename("A/B: Episode?.mkv"), "A_B_ Episode_.mkv");
        assert_eq!(sanitize_filename("..."), "video.mp4");
    }

    #[test]
    fn sizes_and_times_are_said_as_a_mac_says_them() {
        assert_eq!(size(6_534_966), "6.5 MB");
        assert_eq!(size(801_200_000), "801 MB");
        assert_eq!(size(4_700_000_000), "4.7 GB");
        assert_eq!(left(1_000_000_000, 0.0), None);
        assert_eq!(left(10_000_000, 5e6).as_deref(), Some("less than a minute left"));
        assert_eq!(left(3_000_000_000, 1e7).as_deref(), Some("5 minutes left"));
        assert_eq!(left(40_000_000_000, 1e7).as_deref(), Some("1 hour, 7 minutes left"));
        assert_eq!(left(90_000_000_000, 1e7).as_deref(), Some("3 hours left"));
    }

    #[test]
    fn part_files_are_adjacent_to_the_destination() {
        assert_eq!(
            part_path(Path::new("C:/Media/Movie.mkv")),
            PathBuf::from("C:/Media/Movie.mkv.part")
        );
    }
}
