//! New versions. The app looks at its own releases on GitHub, fetches a newer one quietly, checks that it is
//! what GitHub says it is, and puts it in when the app is closed, or at once when somebody presses the button.
//! One switch in the settings turns all of that off; then nothing is asked for unless somebody asks.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, Weak};
use tokio::{sync::Notify, task::JoinHandle};

use crate::{MainWindow, tray};

const LATEST: &str = "https://api.github.com/repos/Skolebot/stremio-mctv/releases/latest";
const PAGES: &str = "https://github.com/Skolebot/stremio-mctv/releases/";
/// The installer's name in each release.
const FILE: &str = "Stremio-TV-Windows.exe";
/// No installer of ours is near this.
const MOST: u64 = 600 * 1024 * 1024;
const FIRST_LOOK: Duration = Duration::from_secs(20);
const NEXT_LOOK: Duration = Duration::from_secs(6 * 60 * 60);

/// A version as it is counted: 1.4.10 comes after 1.4.9.
type Version = (u32, u32, u32);

#[derive(Clone, Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    /// "sha256:…", worked out by GitHub itself.
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Clone)]
struct Update {
    version: Version,
    notes: String,
    /// The link, how large the file is and its fingerprint. None: it can only be fetched by hand.
    file: Option<(String, u64, String)>,
}

/// What the look is told. (`update-state` in the .slint files.)
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(i32)]
enum Phase {
    Current,
    Checking,
    Available,
    UpToDate,
    Failed,
    Fetching,
    Ready,
}

/// How the installer is to go on when it's done.
#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    /// The app was closed: it stays closed.
    Stay,
    Open,
    /// It was put away beside the clock, and goes back there.
    OpenHidden,
}

struct Updater {
    ui: Weak<MainWindow>,
    tray: Option<tray::TrayView>,
    update: Mutex<Option<Update>>,
    /// The installer, checked and waiting.
    ready: Mutex<Option<PathBuf>>,
    wanted: Mutex<Option<After>>,
    busy: AtomicBool,
    /// Somebody pressed the button while it was still being fetched.
    at_once: AtomicBool,
    automatic: AtomicBool,
    look_again: Notify,
}

pub struct UpdaterHandle {
    looking: JoinHandle<()>,
}

/// Starts the installer once everything is closed.
pub(crate) struct InstallerLauncher(Arc<Mutex<Option<Arc<Updater>>>>);
pub(crate) struct InstallerRequest(Arc<Mutex<Option<Arc<Updater>>>>);

impl UpdaterHandle {
    pub fn shutdown(&self) {
        self.looking.abort();
    }
}

impl Drop for UpdaterHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn installer_handoff() -> (InstallerRequest, InstallerLauncher) {
    let shared = Arc::new(Mutex::new(None));
    (InstallerRequest(shared.clone()), InstallerLauncher(shared))
}

impl InstallerLauncher {
    pub(crate) fn launch_pending(self) -> Result<()> {
        let Some(updater) = lock(&self.0).take() else { return Ok(()) };
        let wanted = *lock(&updater.wanted);
        let after = match wanted {
            Some(after) => after,
            None if updater.automatic.load(Ordering::Relaxed) => After::Stay,
            None => return Ok(()),
        };
        let Some(installer) = lock(&updater.ready).take() else { return Ok(()) };
        // (It lay on the disk for a while: the same check once more, right before it is started.)
        let update = lock(&updater.update).clone();
        let fingerprint = update.and_then(|update| update.file).map(|(_, _, fingerprint)| fingerprint);
        ensure!(fingerprint.is_some() && fingerprint == fingerprint_of(&installer).ok(), "the installer on the disk isn't the one that was fetched");
        if after == After::Stay && windows_is_ending() {
            // It would be cut off halfway. Next time.
            return Ok(());
        }
        if let Some(update) = lock(&updater.update).as_ref() {
            let _ = std::fs::write(tried_file(), words(update.version));
        }
        tracing::info!(?after, "the new version is put in");
        launch(&installer, after)
    }
}

pub(crate) fn setup(ui: &MainWindow, tray: Option<&tray::Tray>, request: InstallerRequest) -> UpdaterHandle {
    let automatic = crate::config::load_config().auto_update;
    ui.set_settings_auto_update(automatic);
    let updater = Arc::new(Updater {
        ui: ui.as_weak(),
        tray: tray.map(tray::Tray::view),
        update: Mutex::new(None),
        ready: Mutex::new(None),
        wanted: Mutex::new(None),
        busy: AtomicBool::new(false),
        at_once: AtomicBool::new(false),
        automatic: AtomicBool::new(automatic),
        look_again: Notify::new(),
    });
    *lock(&request.0) = Some(updater.clone());
    updater.show(Phase::Current);

    ui.on_settings_update_action({
        let updater = updater.clone();
        move || {
            if lock(&updater.update).is_some() {
                updater.open_window();
                return;
            }
            let updater = updater.clone();
            tokio::spawn(async move { updater.look(true).await });
        }
    });
    ui.on_update_install({
        let updater = updater.clone();
        move || {
            let updater = updater.clone();
            tokio::spawn(async move { updater.install().await });
        }
    });
    ui.on_update_dismiss({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_update_dialog_open(false);
            }
        }
    });
    ui.on_settings_change_auto_update({
        let updater = updater.clone();
        move |on| {
            updater.automatic.store(on, Ordering::Relaxed);
            let mut config = crate::config::load_config();
            config.auto_update = on;
            crate::config::save_config(&config);
            if let Some(ui) = updater.ui.upgrade() {
                ui.set_settings_auto_update(on);
            }
            if on {
                updater.look_again.notify_one();
            }
        }
    });

    let looking = tokio::spawn(async move {
        // (Not while the first pictures and the streaming server are on their way.)
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            if updater.automatic.load(Ordering::Relaxed) {
                updater.look(false).await;
            }
            tokio::select! {
                () = tokio::time::sleep(NEXT_LOOK) => {}
                () = updater.look_again.notified() => {}
            }
        }
    });
    UpdaterHandle { looking }
}

/// Put away beside the clock, with nothing playing and nothing being downloaded, for a good while: a new version
/// can go in without anybody noticing. True: the app is about to close for it.
pub(crate) fn while_away(ui: &MainWindow) -> bool {
    let wanted = ui.get_settings_auto_update() && ui.get_settings_update_state() == Phase::Ready as i32;
    if wanted {
        ui.invoke_update_install_unseen();
    }
    wanted
}

impl Updater {
    async fn look(self: &Arc<Self>, asked: bool) {
        if lock(&self.ready).is_some() || self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        self.show(Phase::Checking);
        match latest().await {
            Ok(Some(update)) => {
                tracing::info!(version = %words(update.version), "there is a new version");
                // (One that went in before and still isn't there would go round and round: that's for the button.)
                let tried = std::fs::read_to_string(tried_file()).is_ok_and(|tried| tried == words(update.version));
                let fetch = update.file.is_some() && !tried && self.automatic.load(Ordering::Relaxed);
                *lock(&self.update) = Some(update);
                self.show(Phase::Available);
                if asked {
                    self.open_window();
                }
                if fetch {
                    self.fetch().await;
                }
            }
            Ok(None) => {
                *lock(&self.update) = None;
                self.show(Phase::UpToDate);
            }
            Err(error) => {
                tracing::warn!(%error, "could not look for a new version");
                self.show(if asked { Phase::Failed } else { Phase::Current });
            }
        }
        self.busy.store(false, Ordering::Release);
        if self.at_once.swap(false, Ordering::AcqRel) && lock(&self.ready).is_some() {
            self.restart(After::Open);
        }
    }

    async fn fetch(self: &Arc<Self>) {
        let Some((version, (link, size, fingerprint))) =
            lock(&self.update).clone().and_then(|update| Some((update.version, update.file?)))
        else {
            return;
        };
        self.show(Phase::Fetching);
        let folder = crate::paths::get().updates().join(words(version));
        match fetch(&link, size, &fingerprint, &folder, |part| self.show_part(part)).await {
            Ok(installer) => {
                tracing::info!("the new version is here, and is what GitHub says it is");
                *lock(&self.ready) = Some(installer);
                self.show(Phase::Ready);
            }
            Err(error) => {
                tracing::warn!(%error, "the new version could not be fetched");
                self.at_once.store(false, Ordering::Release);
                self.show(Phase::Available);
                self.say(3);
            }
        }
    }

    /// The button: put it in now, and fetch it first if it isn't here yet.
    async fn install(self: &Arc<Self>) {
        if lock(&self.ready).is_some() {
            self.restart(After::Open);
            return;
        }
        let Some(update) = lock(&self.update).clone() else { return };
        if update.file.is_none() {
            let page = format!("{PAGES}tag/v{}", words(update.version));
            if open::that(page).is_err() {
                self.say(2);
            }
            return;
        }
        self.at_once.store(true, Ordering::Release);
        self.say(1);
        if self.busy.swap(true, Ordering::AcqRel) {
            // It's on its way already, and goes in as soon as it's here.
            return;
        }
        self.fetch().await;
        self.busy.store(false, Ordering::Release);
        if self.at_once.swap(false, Ordering::AcqRel) && lock(&self.ready).is_some() {
            self.restart(After::Open);
        }
    }

    /// Closes the app; the installer starts when it's gone (`launch_pending`).
    fn restart(&self, after: After) {
        *lock(&self.wanted) = Some(after);
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    }

    fn show(&self, phase: Phase) {
        let version = lock(&self.update).as_ref().map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |update| words(update.version));
        let by_hand = lock(&self.update).as_ref().is_some_and(|update| update.file.is_none());
        let tray = self.tray.clone();
        let ui = self.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_settings_update_state(phase as i32);
                ui.set_settings_update_version(version.as_str().into());
                ui.set_update_part(0.0);
                ui.set_update_dialog_can_install(!by_hand);
                if phase == Phase::Ready {
                    ui.set_update_installing(false);
                    ui.set_update_dialog_status_state(0);
                }
            }
            if let Some(tray) = tray {
                // (The menu beside the clock knows five of them.)
                let there = matches!(phase, Phase::Available | Phase::Fetching | Phase::Ready);
                tray.set_update_state(if there { Phase::Available as i32 } else { phase as i32 });
                tray.set_update_version(version.as_str().into());
                tray.set_update_can_install(there && !by_hand);
                tray.set_update_installing(phase == Phase::Fetching);
            }
        });
    }

    fn show_part(&self, part: f32) {
        let _ = self.ui.upgrade_in_event_loop(move |ui| ui.set_update_part(part));
    }

    /// A line in the window with what's new: 1 it's being fetched, 2 the page didn't open, 3 it couldn't be fetched.
    fn say(&self, line: i32) {
        let _ = self.ui.upgrade_in_event_loop(move |ui| {
            ui.set_update_installing(line == 1);
            ui.set_update_dialog_status_state(line);
        });
    }

    fn open_window(&self) {
        let Some(update) = lock(&self.update).clone() else { return };
        let _ = self.ui.upgrade_in_event_loop(move |ui| {
            ui.set_update_dialog_version(words(update.version).into());
            ui.set_update_dialog_notes(
                slint::StyledText::from_markdown(&update.notes).unwrap_or_else(|_| slint::StyledText::from_plain_text(&update.notes)),
            );
            ui.set_update_dialog_status_state(0);
            ui.set_update_installing(false);
            ui.set_update_dialog_open(true);
        });
    }
}

/// The app is hidden: puts the new version in and goes back to where it was.
pub(crate) fn setup_unseen(ui: &MainWindow, request: &InstallerRequest) {
    let shared = request.0.clone();
    ui.on_update_install_unseen(move || {
        if let Some(updater) = lock(&shared).as_ref() {
            updater.restart(After::OpenHidden);
        }
    });
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("Stremio-TV/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .context("no way to GitHub")
}

/// This version. (For trying updates out: an older one can be pretended. It can't lead anywhere else than to our
/// own newest release.)
fn this_version() -> Version {
    std::env::var("STREMIO_TV_PRETEND_VERSION").ok().and_then(|text| version(&text)).or_else(|| version(env!("CARGO_PKG_VERSION"))).unwrap_or_default()
}

async fn latest() -> Result<Option<Update>> {
    let text = client()?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("GitHub can't be reached")?
        .error_for_status()
        .context("GitHub didn't answer")?
        .text()
        .await?;
    let release: Release = serde_json::from_str(&text).context("GitHub said something else")?;
    Ok(newer(&release, this_version(), can_install()))
}

fn newer(release: &Release, than: Version, can_install: bool) -> Option<Update> {
    let version = version(&release.tag_name)?;
    if release.draft || release.prerelease || version <= than {
        return None;
    }
    let file = release.assets.iter().find(|asset| asset.name == FILE).and_then(|asset| {
        let fingerprint = asset.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let fits = fingerprint.len() == 64 && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit());
        let ours = asset.browser_download_url.strip_prefix(PAGES).is_some_and(|rest| rest.starts_with("download/"));
        (can_install && fits && ours && asset.size <= MOST).then(|| (asset.browser_download_url.clone(), asset.size, fingerprint))
    });
    Some(Update { version, notes: tidy(release.body.as_deref().unwrap_or_default()), file })
}

fn version(text: &str) -> Option<Version> {
    let mut parts = text.trim().trim_start_matches(['v', 'V']).split('.').map(|part| part.parse::<u32>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn words((a, b, c): Version) -> String {
    format!("{a}.{b}.{c}")
}

/// What's new, without what is only for people who read it on GitHub.
fn tidy(notes: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let whole = !notes.lines().any(|line| line.starts_with("### New"));
    let mut inside = whole;
    for line in notes.lines() {
        if let Some(title) = line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#')) {
            inside = whole || title.starts_with("New") || title.starts_with("Fixed");
            // (The window's own title says that much. The empty line is one of a hard space: others are left out.)
            if inside && !title.starts_with("New") {
                lines.push(format!("\u{a0}\n\n**{title}**"));
            }
        } else if inside {
            lines.push(line.to_owned());
        }
    }
    let text = lines.join("\n");
    let text = text.trim();
    if text.is_empty() { "Fixes and improvements.".to_owned() } else { text.chars().take(6_000).collect() }
}

/// Only where our installer has put it: a copy from an unpacked folder is left as it is.
fn can_install() -> bool {
    cfg!(windows)
        && std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("unins000.exe").is_file())).unwrap_or(false)
}

fn fingerprint_of(file: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(file)?, &mut hash)?;
    Ok(hex(&hash.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn fetch(link: &str, size: u64, fingerprint: &str, folder: &Path, part: impl Fn(f32)) -> Result<PathBuf> {
    let place = folder.join(FILE);
    // What older versions left behind isn't needed any more.
    if let Some(all) = folder.parent()
        && let Ok(others) = std::fs::read_dir(all)
    {
        for other in others.flatten().filter(|other| other.path() != folder) {
            let _ = std::fs::remove_dir_all(other.path());
        }
    }
    std::fs::create_dir_all(folder).context("no place for it")?;
    if place.is_file() {
        let there = place.clone();
        if tokio::task::spawn_blocking(move || fingerprint_of(&there)).await?.is_ok_and(|there| there == fingerprint) {
            return Ok(place);
        }
    }
    let half = folder.join("fetching");
    let mut out = std::fs::File::create(&half).context("no place for it")?;
    let mut answer = client()?.get(link).send().await?.error_for_status()?;
    let (mut hash, mut done, mut told) = (Sha256::new(), 0_u64, 0_u64);
    while let Some(bytes) = answer.chunk().await? {
        done += bytes.len() as u64;
        ensure!(done <= size, "it's larger than it should be");
        hash.update(&bytes);
        out.write_all(&bytes)?;
        if done * 100 / size.max(1) > told {
            told = done * 100 / size.max(1);
            part(told as f32 / 100.0);
        }
    }
    out.sync_all()?;
    drop(out);
    if done != size || hex(&hash.finalize()) != fingerprint {
        let _ = std::fs::remove_file(&half);
        bail!("it isn't what GitHub says it is");
    }
    let _ = std::fs::remove_file(&place);
    std::fs::rename(&half, &place)?;
    Ok(place)
}

/// Which version was put in last.
fn tried_file() -> PathBuf {
    crate::paths::get().updates().join("tried")
}

fn windows_is_ending() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
        // SAFETY: only asks.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }
    #[cfg(not(windows))]
    false
}

/// The installer looks for this file when it's done: somebody opened the app while it was at work.
fn reopen_file() -> PathBuf {
    crate::paths::get().updates().join("reopen")
}

#[cfg(windows)]
fn launch(installer: &Path, after: After) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let _ = std::fs::remove_file(reopen_file());
    let mut command = std::process::Command::new(installer);
    command.args([if after == After::Open { "/SILENT" } else { "/VERYSILENT" }, "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"]);
    match after {
        After::Open => {}
        // (In quotes of its own: Windows' own rules for them aren't the installer's.)
        After::Stay => {
            command.raw_arg(format!("/reopenfile=\"{}\"", reopen_file().display()));
        }
        After::OpenHidden => {
            command.arg("/startargs=--start-hidden");
        }
    }
    command.spawn().context("the installer didn't start")?;
    Ok(())
}

#[cfg(not(windows))]
fn launch(_installer: &Path, _after: After) -> Result<()> {
    bail!("only on Windows")
}

/// The app was opened while a new version is still being put in: it comes by itself when that's done.
/// True: this start is to end here.
pub(crate) fn being_replaced() -> bool {
    // (The installer itself starts the app while it is still there.)
    if std::env::args().any(|argument| argument == "--after-setup") {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
        };
        let name: Vec<u16> = "StremioTVSetup\0".encode_utf16().collect();
        // SAFETY: a name that ends in 0; what comes back is closed again.
        let there = unsafe {
            let handle = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
            if !handle.is_null() {
                CloseHandle(handle);
            }
            !handle.is_null()
        };
        if there {
            if crate::paths::initialize().is_ok() {
                let _ = std::fs::write(reopen_file(), b"");
            }
        }
        there
    }
    #[cfg(not(windows))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag, "body": "**Download it.**\n\n### New in 2\n\n- **One** thing\n\n### Good to know\n\n- Else",
            "assets": [
                {"name": "SHA256SUMS.txt", "size": 5, "browser_download_url": "https://github.com/x", "digest": null},
                {"name": FILE, "size": 10, "browser_download_url": format!("{PAGES}download/{tag}/{FILE}"), "digest": format!("sha256:{}", "A1".repeat(32))},
            ],
        }))
        .unwrap()
    }

    #[test]
    fn versions_are_counted_not_read() {
        assert!(version("v1.4.10") > version("1.4.9"));
        assert!(version("2.0.0") > version("1.99.99"));
        for wrong in ["1.4", "1.4.0-beta.1", "1.4.0.1", "", "x"] {
            assert_eq!(version(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_a_newer_one_counts() {
        assert!(newer(&release("v1.4.0"), (1, 4, 0), true).is_none());
        assert!(newer(&release("v1.3.9"), (1, 4, 0), true).is_none());
        let update = newer(&release("v1.4.1"), (1, 4, 0), true).unwrap();
        assert_eq!(update.file.unwrap().2, "a1".repeat(32));
        let mut early = release("v1.5.0");
        early.prerelease = true;
        assert!(newer(&early, (1, 4, 0), true).is_none());
    }

    #[test]
    fn only_our_own_file_with_a_fingerprint_is_put_in() {
        let none = |change: fn(&mut Asset), can: bool| {
            let mut release = release("v9.0.0");
            change(&mut release.assets[1]);
            newer(&release, (1, 0, 0), can).unwrap().file.is_none()
        };
        assert!(!none(|_| {}, true));
        assert!(none(|_| {}, false));
        assert!(none(|asset| asset.digest = None, true));
        assert!(none(|asset| asset.digest = Some("sha256:12".into()), true));
        assert!(none(|asset| asset.browser_download_url = "https://github.com/other/one/releases/download/v9/x.exe".into(), true));
        assert!(none(|asset| asset.size = MOST + 1, true));
    }

    #[test]
    fn the_notes_say_what_is_new() {
        assert_eq!(tidy(release("v1.0.0").body.as_deref().unwrap()), "- **One** thing");
        assert_eq!(tidy("Just this."), "Just this.");
        assert_eq!(tidy(""), "Fixes and improvements.");
    }
}
