//! The profiles of a Stremio account, the ones Stremio's own apps show: each is an account of its own, with its
//! addons, library and history, that the main one can open. Nothing is copied: opening one signs in as it.

use crate::{
    AppModel, MainWindow, StremioProfile,
    navigation::{NavigationController, NavigationIntent, Tab},
    profile_card, profiles,
};
use core_env::DesktopEnv;
use credential_store::{CredentialError, CredentialRef, CredentialStore, SecretKind, SecretValue};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use slint::{ComponentHandle, Model, Rgba8Pixel, SharedPixelBuffer};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};
use stremio_core::{
    constants::API_URL,
    runtime::{
        Runtime, RuntimeAction,
        msg::{Action, ActionCtx, Event},
    },
    types::{
        api::{APIResult, AuthRequest, FetchRequestParams, fetch_api},
        profile::Settings,
    },
};
use tokio::sync::oneshot;

const LIST: &str = "stremio-profiles";
const PIN: &str = "stremio-profile-pin";
/// How many pictures Stremio has to choose from.
const PICTURES: usize = 12;

static STORE: OnceLock<Arc<dyn CredentialStore>> = OnceLock::new();
static STATE: Mutex<State> = Mutex::new(State {
    main_key: None,
    account: None,
    pictures: BTreeMap::new(),
    opening: None,
    gate: false,
});

struct State {
    /// The main account's key, while another profile is open.
    main_key: Option<String>,
    account: Option<Account>,
    /// The pictures, by their links.
    pictures: BTreeMap<String, Looks>,
    opening: Option<(String, oneshot::Sender<Result<(), String>>)>,
    /// Nobody has said yet who is watching.
    gate: bool,
}

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// A picture, as a card, and its colours.
#[derive(Clone)]
struct Looks {
    plain: Pixels,
    card: Pixels,
    tones: [[u8; 3]; 4],
}

impl Looks {
    fn of(plain: Pixels) -> Self {
        let made = profile_card::make(plain.as_bytes(), plain.width() as usize, plain.height() as usize);
        let pixels = |bytes: &[u8], side: usize| Pixels::clone_from_slice(bytes, side as u32, side as u32);
        Self { card: pixels(&made.card, profile_card::SIDE), tones: made.tones, plain }
    }
}

/// For whoever has no picture: the same shape, in grey.
fn blank() -> &'static Looks {
    static BLANK: std::sync::OnceLock<Looks> = std::sync::OnceLock::new();
    BLANK.get_or_init(|| Looks::of(Pixels::clone_from_slice(&[0x6c, 0x71, 0x7d, 255], 1, 1)))
}

/// What is known of the account, kept for the next start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Account {
    main: String,
    /// How many profiles it may have.
    room: usize,
    profiles: Vec<Person>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Person {
    id: String,
    name: String,
    has_pin: bool,
    manages_addons: bool,
    locked: bool,
    avatar: Option<i32>,
    gravatar: Option<String>,
}

#[derive(Deserialize)]
struct User {
    #[serde(rename = "_id")]
    id: String,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    premium_expire: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(default, rename = "premiumPrefs")]
    premium_prefs: Option<Prefs>,
    #[serde(default)]
    features: Option<Features>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prefs {
    #[serde(default)]
    catalog_weights: Option<Value>,
    #[serde(default)]
    user_profiles: Option<HashMap<String, Kept>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    name: Option<String>,
    has_pin: Option<bool>,
    can_manage_addons: Option<bool>,
    locked: Option<bool>,
    avatar: Option<i32>,
    gravatar: Option<String>,
}

#[derive(Deserialize)]
struct Features {
    #[serde(default)]
    profiles: usize,
    #[serde(default, rename = "catalogWeights")]
    catalog_weights: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    auth_key: String,
    user: Value,
}

/// A request to Stremio that its core doesn't know.
#[derive(Clone, Serialize)]
#[serde(transparent)]
struct Ask {
    #[serde(skip)]
    path: &'static str,
    body: Value,
}

impl FetchRequestParams<Value> for Ask {
    fn endpoint(&self) -> url::Url {
        API_URL.clone()
    }
    fn method(&self) -> Method {
        Method::POST
    }
    fn path(&self) -> String {
        self.path.to_owned()
    }
    fn query(&self) -> Option<String> {
        None
    }
    fn body(self) -> Value {
        self.body
    }
}

enum Trouble {
    /// Stremio can't be reached.
    Away,
    Said(String),
}

impl Trouble {
    fn words(self) -> String {
        match self {
            Self::Away => "Stremio can’t be reached. Check your internet connection.".to_owned(),
            Self::Said(words) => words,
        }
    }
}

async fn ask<T: for<'de> Deserialize<'de> + Send + 'static>(path: &'static str, body: Value) -> Result<T, Trouble> {
    match fetch_api::<DesktopEnv, _, _, T>(&Ask { path, body }).await {
        Ok(APIResult::Ok(answer)) => Ok(answer),
        Ok(APIResult::Err(error)) => Err(Trouble::Said(match error.message.as_str() {
            "Incorrect PIN." => "That PIN isn’t right.".to_owned(),
            "Session does not exist" => "You’ve been signed out. Please sign in again.".to_owned(),
            message => message.to_owned(),
        })),
        Err(_) => Err(Trouble::Away),
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn install(store: Arc<dyn CredentialStore>) {
    let _ = STORE.set(store);
}

fn main_key_place(local: &profiles::ProfileId) -> Result<CredentialRef, CredentialError> {
    CredentialRef::new(format!("stremio-main/{}", local.as_str()))
}

async fn load_main_key(local: &profiles::ProfileId) -> Option<String> {
    let value = STORE.get()?.get(&main_key_place(local).ok()?).await.ok()?;
    String::from_utf8(value.into_bytes()).ok()
}

async fn keep_main_key(local: &profiles::ProfileId, key: Option<&str>) -> Result<(), CredentialError> {
    let store = STORE.get().ok_or(CredentialError::Unavailable)?;
    let place = main_key_place(local)?;
    match key {
        Some(key) => store.put(&place, SecretKind::StremioAuth, SecretValue::new(key.as_bytes().to_vec())).await,
        None => match store.delete(&place).await {
            Err(CredentialError::Missing) => Ok(()),
            done => done,
        },
    }
}

impl Account {
    fn of(user: &User) -> Self {
        let main = user.parent_id.clone().filter(|id| !id.is_empty()).unwrap_or_else(|| user.id.clone());
        let mut people: Vec<Person> = user
            .premium_prefs
            .as_ref()
            .and_then(|prefs| prefs.user_profiles.as_ref())
            .into_iter()
            .flatten()
            .map(|(id, kept)| Person {
                id: id.clone(),
                name: kept.name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| "Profile".to_owned()),
                has_pin: kept.has_pin.unwrap_or(false),
                manages_addons: kept.can_manage_addons.unwrap_or(true),
                locked: kept.locked.unwrap_or(false),
                avatar: kept.avatar,
                gravatar: kept.gravatar.clone(),
            })
            .collect();
        // As in Stremio's own apps: the main one first, then in the order they were made.
        people.sort_by_key(|person| (person.id != main, person.id.clone()));
        let supporter = user.premium_expire.is_some_and(|until| until > chrono::Utc::now());
        let room = user.features.as_ref().map_or(if supporter { 6 } else { 1 }, |features| features.profiles);
        Self { main, room, profiles: people }
    }

    fn person(&self, id: &str) -> Option<&Person> {
        self.profiles.iter().find(|person| person.id == id)
    }

    /// Are there several to choose from?
    fn several(&self) -> bool {
        self.profiles.len() > 1
    }
}

/// Everybody on this account: who, their name and their picture.
pub fn people() -> Vec<(String, String, String)> {
    let state = state();
    let Some(account) = &state.account else { return Vec::new() };
    account.profiles.iter().map(|person| (person.id.clone(), person.name.clone(), picture_link(person).unwrap_or_default())).collect()
}

fn picture_link(person: &Person) -> Option<String> {
    let own = person.gravatar.as_deref().and_then(gravatar_hash);
    own.map(|hash| format!("https://gravatar.com/avatar/{hash}?s=512&r=g&d=404")).or_else(|| stremio_picture(person.avatar?))
}

fn stremio_picture(number: i32) -> Option<String> {
    (0..PICTURES as i32).contains(&number).then(|| format!("https://www.stremio.com/images/avatars/avatar-{number}.png"))
}

/// Only what is Gravatar's is asked for: the link comes from the account.
fn gravatar_hash(link: &str) -> Option<String> {
    let link = url::Url::parse(link).ok()?;
    let host = link.host_str()?;
    if link.scheme() != "https" || !(host == "gravatar.com" || host.ends_with(".gravatar.com")) {
        return None;
    }
    let hash = link.path().strip_prefix("/avatar/")?.split('.').next()?.to_ascii_lowercase();
    (hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(hash)
}

type App = Arc<Runtime<DesktopEnv, AppModel>>;

/// Who is signed in: the account's number and its key.
fn signed_in(runtime: &App) -> Option<(String, String)> {
    let model = runtime.model().ok()?;
    let auth = model.ctx.profile.auth.as_ref()?;
    Some((auth.user.id.to_string(), auth.key.to_string()))
}

/// The main profile decides who may change addons. (Says so when it isn't allowed.)
pub fn may_change_addons(ui: &slint::Weak<MainWindow>) -> bool {
    let Some(ui) = ui.upgrade() else { return true };
    let locked = ui.get_stremio_addons_locked();
    if locked {
        ui.set_notice("This profile can’t change its addons. The main profile can allow it.".into());
    }
    !locked
}

fn settings_of(runtime: &App) -> Option<Settings> {
    Some(runtime.model().ok()?.ctx.profile.settings.clone())
}

fn on_screen(ui: &slint::Weak<MainWindow>, change: impl FnOnce(MainWindow) + Send + 'static) {
    let _ = ui.upgrade_in_event_loop(change);
}

/// Shows what is known.
fn show(ui: &slint::Weak<MainWindow>, runtime: &App) {
    let current = signed_in(runtime).map(|(id, _)| id).unwrap_or_default();
    let (account, files, main_known) = {
        let state = state();
        (state.account.clone().unwrap_or_default(), state.pictures.clone(), state.main_key.is_some())
    };
    let signed_in = !current.is_empty();
    on_screen(ui, move |ui| {
        let looks = |link: Option<String>| link.and_then(|link| files.get(&link));
        let image = |pixels: Option<&Pixels>| pixels.cloned().map(slint::Image::from_rgba8).unwrap_or_default();
        let tone = |person: &Person, which: usize| {
            let [red, green, blue] = looks(picture_link(person)).unwrap_or(blank()).tones[which];
            slint::Color::from_rgb_u8(red, green, blue)
        };
        let people: Vec<StremioProfile> = account
            .profiles
            .iter()
            .map(|person| StremioProfile {
                id: person.id.as_str().into(),
                name: person.name.as_str().into(),
                letter: person.name.chars().take(1).flat_map(char::to_uppercase).collect::<String>().into(),
                picture: image(looks(picture_link(person)).map(|looks| &looks.plain)),
                card: image(Some(&looks(picture_link(person)).unwrap_or(blank()).card)),
                tone_a: tone(person, 0),
                tone_b: tone(person, 1),
                tone_c: tone(person, 2),
                tone_d: tone(person, 3),
                avatar: person.avatar.filter(|_| person.gravatar.is_none()).unwrap_or(-1),
                has_pin: person.has_pin,
                main: person.id == account.main,
                current: person.id == current,
                locked: person.locked,
                manages_addons: person.manages_addons,
            })
            .collect();
        let own = people.iter().find(|person| person.current).cloned().unwrap_or_default();
        let place = people.iter().position(|person| person.current).unwrap_or(0);
        ui.set_stremio_profile_own(i32::try_from(place).unwrap_or(0));
        let is_main = signed_in && current == account.main;
        ui.set_stremio_profile_name(if account.several() { own.name.clone() } else { "".into() });
        ui.set_stremio_profile_picture(own.picture.clone());
        ui.set_stremio_addons_locked(signed_in && account.person(&current).is_some_and(|person| !person.manages_addons));
        ui.set_stremio_profiles_editable(is_main);
        ui.set_stremio_profiles_room(is_main && account.profiles.len().max(1) < account.room);
        ui.set_stremio_profiles_switchable(signed_in && account.several() && (is_main || main_known));
        // (The same people again: they stay where they are, also one who is just on the way to the sidebar.)
        let there = ui.get_stremio_profiles();
        if there.row_count() == people.len() && there.iter().zip(&people).all(|(old, new)| old.id == new.id) {
            for (place, person) in people.into_iter().enumerate() {
                there.set_row_data(place, person);
            }
        } else {
            ui.set_stremio_profiles(slint::ModelRc::new(slint::VecModel::from(people)));
        }
        let pictures: Vec<slint::Image> = (0..PICTURES as i32).map(|number| image(looks(stremio_picture(number)).map(|looks| &looks.plain))).collect();
        ui.set_stremio_pictures(slint::ModelRc::new(slint::VecModel::from(pictures)));
    });
}

/// Fetches the pictures that are missing, and shows them as they come.
fn fetch_pictures(ui: slint::Weak<MainWindow>, runtime: App, all: bool) {
    tokio::spawn(async move {
        let mut links: Vec<String> = state().account.iter().flat_map(|account| account.profiles.iter().filter_map(picture_link)).collect();
        if all {
            links.extend((0..PICTURES as i32).filter_map(stremio_picture));
        }
        links.sort();
        links.dedup();
        links.retain(|link| !state().pictures.contains_key(link));
        if links.is_empty() {
            return;
        }
        let files = futures::future::join_all(links.into_iter().map(|link| async move {
            let plain = crate::image_cache::picture(&link).await?;
            tokio::task::spawn_blocking(move || (link, Looks::of(plain))).await.ok()
        }))
        .await;
        state().pictures.extend(files.into_iter().flatten());
        show(&ui, &runtime);
    });
}

/// How this profile wants its Home. (Asked with its own key: the main one's answer is about the main profile.)
fn refresh_rows(ui: slint::Weak<MainWindow>, runtime: App) {
    tokio::spawn(async move {
        let Some((id, key)) = signed_in(&runtime) else { return };
        let Ok(user) = ask::<User>("getUser", json!({"type": "GetUser", "authKey": key})).await else { return };
        let supporter = user.premium_expire.is_some_and(|until| until > chrono::Utc::now());
        let shared = user.features.as_ref().map_or(supporter, |features| features.catalog_weights);
        let addons = runtime.model().map(|model| model.ctx.profile.addons.clone()).unwrap_or_default();
        if crate::home_rows::heard(&id, user.premium_prefs.and_then(|prefs| prefs.catalog_weights), shared, &addons).await {
            on_screen(&ui, move |ui| crate::models::board::again(&ui, &runtime));
        }
    });
}

/// A pass for what Stremio does for its supporters only, good for a while.
pub async fn supporter_token(key: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pass {
        token: String,
        #[serde(default)]
        expires_in: i64,
    }
    static KEPT: Mutex<Option<(String, String, i64)>> = Mutex::new(None);
    let now = chrono::Utc::now().timestamp();
    let kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    if let Some((_, token, _)) = kept.filter(|(whose, _, until)| whose == key && now < *until) {
        return Ok(token);
    }
    let pass: Pass = ask("supporterToken", json!({"type": "SupporterToken", "authKey": key, "audience": "subsync"})).await.map_err(Trouble::words)?;
    *KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((key.to_owned(), pass.token.clone(), now + pass.expires_in - 60));
    Ok(pass.token)
}

pub async fn save_rows(runtime: &App, weights: Value) -> Result<(), String> {
    let (_, key) = signed_in(runtime).ok_or("Nobody is signed in.")?;
    ask::<Value>("premiumPrefs/saveCatalogWeights", json!({"type": "SaveCatalogWeights", "authKey": key, "catalogWeights": weights})).await.map(drop).map_err(Trouble::words)
}

/// Everybody on the account that is signed in, and the main one's key. (Nothing before that's known.)
pub fn main_account(runtime: &App) -> Option<(std::collections::BTreeSet<String>, String)> {
    let (here, own_key) = signed_in(runtime)?;
    let state = state();
    let account = state.account.as_ref()?;
    let key = state.main_key.clone().or_else(|| (here == account.main).then_some(own_key))?;
    Some((account.profiles.iter().map(|person| person.id.clone()).chain([account.main.clone()]).collect(), key))
}

/// The title of one entry in an account's library.
pub async fn library_entry(key: &str, id: &str) -> Result<Option<String>, String> {
    let found: Vec<Value> = ask("datastoreGet", json!({"authKey": key, "collection": "libraryItem", "ids": [id], "all": false})).await.map_err(Trouble::words)?;
    Ok(found.iter().find(|entry| entry["_id"] == id).and_then(|entry| entry["name"].as_str()).map(str::to_owned))
}

pub async fn save_library_entry(key: &str, entry: &stremio_core::types::library::LibraryItem) -> Result<(), String> {
    ask::<Value>("datastorePut", json!({"authKey": key, "collection": "libraryItem", "changes": [entry]})).await.map(drop).map_err(Trouble::words)
}

async fn keep_account(account: &Account) {
    if let (Ok(local), Ok(text)) = (profiles::active_profile_id().await, serde_json::to_string(account))
        && let Err(error) = profiles::set_setting(&local, LIST, &text).await
    {
        tracing::warn!(%error, "could not keep the list of Stremio profiles");
    }
}

/// Asks Stremio for the list. The main account's key sees it all.
async fn refresh(ui: &slint::Weak<MainWindow>, runtime: &App) -> Result<(), Trouble> {
    let Some((_, own_key)) = signed_in(runtime) else {
        return Ok(());
    };
    let key = state().main_key.clone().unwrap_or(own_key);
    let user: User = ask("getUser", json!({"type": "GetUser", "authKey": key})).await?;
    let account = Account::of(&user);
    tracing::info!(profiles = account.profiles.len(), room = account.room, "Stremio profiles");
    state().account = Some(account.clone());
    keep_account(&account).await;
    show(ui, runtime);
    tokio::spawn(crate::friends::share());
    fetch_pictures(ui.clone(), runtime.clone(), false);
    Ok(())
}

/// At the start, before anything is shown: whoever is watching says so first, if there are several.
pub async fn start(ui: &MainWindow, runtime: &App) {
    let Ok(local) = profiles::active_profile_id().await else { return };
    let kept = profiles::setting(&local, LIST).await.ok().flatten().and_then(|text| serde_json::from_str::<Account>(&text).ok());
    let main_key = load_main_key(&local).await;
    let here = signed_in(runtime);
    crate::home_rows::load(here.as_ref().map_or("", |(id, _)| id.as_str())).await;
    crate::player_habits::load(here.as_ref().map_or("", |(id, _)| id.as_str())).await;
    crate::live_kept::load(here.as_ref().map_or("", |(id, _)| id.as_str())).await;
    crate::playlists::load(here.as_ref().map_or("", |(id, _)| id.as_str())).await;
    crate::friends::load(here.as_ref().map_or("", |(id, _)| id.as_str())).await;
    let still_open = crate::pin_timer::still_open().await;
    let gate = !still_open && here.as_ref().zip(kept.as_ref()).is_some_and(|((id, _), account)| account.several() && account.person(id).is_some());
    {
        let mut state = state();
        state.main_key = main_key;
        state.account = kept.filter(|_| here.is_some());
        state.gate = gate;
    }
    let weak = ui.as_weak();
    let known = state().account.is_some();
    if gate {
        ui.set_stremio_picker_gate(true);
        ui.set_show_stremio_picker(true);
    }
    show(&weak, runtime);
    fetch_pictures(weak.clone(), runtime.clone(), false);
    let runtime = runtime.clone();
    if here.is_some() {
        refresh_rows(weak.clone(), runtime.clone());
        tokio::spawn(async move {
            match refresh(&weak, &runtime).await {
                // Signed in since before the app knew profiles: here they are.
                Ok(()) if !known && state().account.as_ref().is_some_and(Account::several) => {
                    on_screen(&weak, |ui| ui.set_show_stremio_picker(true));
                }
                Ok(()) => {}
                Err(trouble) => tracing::warn!(why = %trouble.words(), "the Stremio profiles aren’t known"),
            }
        });
    }
}

/// What the core says about signing in and out.
pub fn heard(event: &Event, ui: &slint::Weak<MainWindow>, runtime: &App) {
    match event {
        Event::UserAuthenticated { auth_request } => {
            let opening = take_opening(auth_request);
            if let Some(done) = opening {
                let _ = done.send(Ok(()));
                return;
            }
            // Somebody has signed in: a new account, with profiles of its own perhaps.
            let (ui, runtime) = (ui.clone(), runtime.clone());
            tokio::spawn(async move {
                forget().await;
                crate::home_rows::load(&signed_in(&runtime).map(|(id, _)| id).unwrap_or_default()).await;
                crate::player_habits::load(&signed_in(&runtime).map(|(id, _)| id).unwrap_or_default()).await;
                crate::live_kept::load(&signed_in(&runtime).map(|(id, _)| id).unwrap_or_default()).await;
                crate::playlists::load(&signed_in(&runtime).map(|(id, _)| id).unwrap_or_default()).await;
                crate::friends::load(&signed_in(&runtime).map(|(id, _)| id).unwrap_or_default()).await;
                refresh_rows(ui.clone(), runtime.clone());
                if refresh(&ui, &runtime).await.is_ok() && state().account.as_ref().is_some_and(Account::several) {
                    state().gate = true;
                    on_screen(&ui, |ui| {
                        ui.set_stremio_picker_gate(true);
                        ui.set_show_stremio_picker(true);
                    });
                }
            });
        }
        Event::Error { error, source } => {
            if let Event::UserAuthenticated { auth_request } = source.as_ref()
                && let Some(done) = take_opening(auth_request)
            {
                let _ = done.send(Err(crate::event_loop::in_words(error).0));
            }
        }
        Event::UserLoggedOut { .. } => {
            let (ui, runtime) = (ui.clone(), runtime.clone());
            tokio::spawn(async move {
                // The main account was only put aside: it is signed out as well.
                let main_key = state().main_key.clone();
                forget().await;
                crate::home_rows::load("").await;
                crate::player_habits::load("").await;
                crate::live_kept::load("").await;
                crate::playlists::load("").await;
                crate::friends::load("").await;
                show(&ui, &runtime);
                on_screen(&ui, |ui| {
                    ui.set_show_stremio_picker(false);
                    ui.set_stremio_picker_gate(false);
                });
                if let Some(key) = main_key {
                    let _ = ask::<Value>("logout", json!({"type": "Logout", "authKey": key})).await;
                }
            });
        }
        _ => {}
    }
}

fn take_opening(request: &AuthRequest) -> Option<oneshot::Sender<Result<(), String>>> {
    let AuthRequest::LoginWithToken { token } = request else { return None };
    state().opening.take_if(|(key, _)| key == token).map(|(_, done)| done)
}

async fn forget() {
    {
        let mut state = state();
        state.main_key = None;
        state.account = None;
        state.gate = false;
    }
    let Ok(local) = profiles::active_profile_id().await else { return };
    let _ = keep_main_key(&local, None).await;
    let _ = profiles::delete_setting(&local, LIST).await;
    let _ = profiles::delete_setting(&local, PIN).await;
}

/// Opens a profile. True when it is another one than before.
async fn open(id: &str, pin: &str, runtime: &App) -> Result<bool, String> {
    let local = profiles::active_profile_id().await.map_err(|error| error.to_string())?;
    let (here, own_key) = signed_in(runtime).ok_or("Sign in to Stremio first.")?;
    let (account, main_key) = {
        let state = state();
        (state.account.clone().ok_or("The profiles aren’t known yet. Try again in a moment.")?, state.main_key.clone())
    };
    let person = account.person(id).ok_or("That profile is gone.")?;
    if person.id == here && !person.has_pin {
        return Ok(false);
    }
    let key = main_key.or_else(|| (here == account.main).then(|| own_key.clone())).ok_or("Sign in with the main account to switch.")?;
    let session: Session = match ask("premiumPrefs/authenticateProfile", json!({"type": "AuthenticateProfile", "authKey": key, "profileId": id, "pin": pin})).await {
        Ok(session) => session,
        // Without internet whoever was here last can go on with their own PIN.
        Err(Trouble::Away) if person.id == here => {
            let kept = profiles::setting(&local, PIN).await.ok().flatten().unwrap_or_default();
            let (who, hash) = kept.split_once(' ').unwrap_or_default();
            return if who == here && profiles::pin_matches(pin, hash) { Ok(false) } else { Err(Trouble::Away.words()) };
        }
        Err(trouble) => return Err(trouble.words()),
    };
    if person.has_pin
        && let Ok(hash) = profiles::pin_hash(pin)
    {
        let _ = profiles::set_setting(&local, PIN, &format!("{id} {hash}")).await;
    }
    if person.id == here {
        return Ok(false);
    }

    // Each keeps the settings it had on this PC; a new one begins with those that are here.
    let settings = settings_of(runtime);
    if let Some(text) = settings.as_ref().and_then(|settings| serde_json::to_string(settings).ok()) {
        let _ = profiles::set_setting(&local, &format!("stremio-settings:{here}"), &text).await;
    }
    let kept = profiles::setting(&local, &format!("stremio-settings:{id}")).await.ok().flatten();
    let theirs = kept.and_then(|text| serde_json::from_str::<Settings>(&text).ok());
    let next_settings = match (theirs, settings) {
        (Some(mut theirs), Some(now)) => {
            theirs.streaming_server_url = now.streaming_server_url;
            Some(theirs)
        }
        (theirs, now) => theirs.or(now),
    };

    // The main key first: with a profile open and the key lost there would be no way back.
    let next_main = (id != account.main).then_some(key);
    if let Some(key) = &next_main {
        keep_main_key(&local, Some(key)).await.map_err(|_| "Windows couldn’t keep the main account’s key.".to_owned())?;
    }
    let (done, wait) = oneshot::channel();
    core_env::open_session(&session.auth_key, session.user);
    state().opening = Some((session.auth_key.clone(), done));
    runtime.dispatch(RuntimeAction {
        field: None,
        action: Action::Ctx(ActionCtx::Authenticate(AuthRequest::LoginWithToken { token: session.auth_key })),
    });
    let opened = match tokio::time::timeout(Duration::from_secs(45), wait).await {
        Ok(Ok(opened)) => opened,
        _ => Err("It took too long. Try again.".to_owned()),
    };
    if let Err(why) = opened {
        state().opening = None;
        if state().main_key.is_none() {
            let _ = keep_main_key(&local, None).await;
        }
        return Err(why);
    }
    if next_main.is_none() {
        let _ = keep_main_key(&local, None).await;
    }
    state().main_key = next_main;
    if let Some(settings) = next_settings {
        runtime.dispatch(RuntimeAction { field: None, action: Action::Ctx(ActionCtx::UpdateSettings(settings)) });
    }
    Ok(true)
}

/// A profile as it is typed in: new without a number.
struct Form {
    id: String,
    name: String,
    avatar: Option<i32>,
    /// None: as it was. Empty: none any more.
    pin: Option<String>,
    copy_addons: bool,
    manages_addons: bool,
}

impl Form {
    fn body(&self, key: &str, before: Option<&Person>) -> Result<(&'static str, Value), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the profile a name.".to_owned());
        }
        if self.pin.as_deref().is_some_and(|pin| !pin.is_empty() && (pin.len() != 4 || !pin.bytes().all(|b| b.is_ascii_digit()))) {
            return Err("A PIN is four numbers.".to_owned());
        }
        let Some(before) = before else {
            return Ok(("premiumPrefs/createProfile", json!({
                "type": "CreateProfile", "authKey": key, "name": name, "cloneAddons": self.copy_addons,
                "pin": self.pin.as_deref().filter(|pin| !pin.is_empty()), "canManageAddons": self.manages_addons,
                "avatar": self.avatar, "gravatarHash": null,
            })));
        };
        // Only what is different: a picture from Gravatar stays, for one.
        let avatar = self.avatar.filter(|avatar| before.avatar != Some(*avatar) || before.gravatar.is_some());
        Ok(("premiumPrefs/updateProfile", json!({
            "type": "UpdateProfile", "authKey": key, "profileId": self.id,
            "name": (name != before.name).then_some(name), "pin": self.pin,
            "canManageAddons": (self.manages_addons != before.manages_addons).then_some(self.manages_addons),
            "avatar": avatar, "gravatarHash": (avatar.is_some() && before.gravatar.is_some()).then_some(""),
        })))
    }
}

fn main_session(runtime: &App) -> Result<(String, Account), String> {
    let (here, key) = signed_in(runtime).ok_or("Sign in to Stremio first.")?;
    let account = state().account.clone().ok_or("The profiles aren’t known yet. Try again in a moment.")?;
    if here != account.main {
        return Err("Only the main profile can change them.".to_owned());
    }
    Ok((key, account))
}

pub fn setup(ui: &MainWindow, runtime: &App, navigation: &NavigationController, leave: Arc<dyn Fn(&MainWindow) + Send + Sync>) {
    crate::pin_timer::setup(ui, {
        let (runtime, leave) = (runtime.clone(), leave.clone());
        move |ui| {
            // Only a profile that has a PIN can ask for it.
            let here = signed_in(&runtime).map(|(id, _)| id).unwrap_or_default();
            let locks = state().account.as_ref().is_some_and(|account| account.several() && account.person(&here).is_some_and(|person| person.has_pin));
            if locks {
                state().gate = true;
                leave(ui);
                ui.set_stremio_picker_gate(true);
                ui.set_show_stremio_picker(true);
            }
            locks
        }
    });
    ui.on_stremio_profile_chosen({
        let (ui, runtime, navigation) = (ui.as_weak(), runtime.clone(), navigation.clone());
        move |id, pin| {
            let (ui, runtime, navigation, leave) = (ui.clone(), runtime.clone(), navigation.clone(), leave.clone());
            let (id, pin) = (id.to_string(), pin.to_string());
            if let Some(ui) = ui.upgrade() {
                ui.set_stremio_picker_busy(true);
                ui.set_stremio_picker_error("".into());
            }
            tokio::spawn(async move {
                let result = open(&id, &pin, &runtime).await;
                let runtime_there = runtime.clone();
                if let Ok(another) = &result {
                    tracing::info!(another, "a Stremio profile was opened");
                    state().gate = false;
                    crate::pin_timer::restart(false);
                    if *another {
                        crate::home_rows::load(&id).await;
                        crate::player_habits::load(&id).await;
                        crate::live_kept::load(&id).await;
                        crate::playlists::load(&id).await;
                        crate::friends::load(&id).await;
                        refresh_rows(ui.clone(), runtime.clone());
                    }
                }
                on_screen(&ui, move |ui| {
                    if result.is_err() {
                        ui.set_stremio_picker_busy(false);
                    }
                    match result {
                        Ok(another) => {
                            if another {
                                leave(&ui);
                                navigation.dispatch_and_project(&ui, NavigationIntent::SelectTab(Tab::Board));
                                // (What changed while another page was open is drawn when Home is.)
                                crate::sync_tab_from_model(Tab::Board, &runtime_there, &ui, &ui.as_weak(), &navigation);
                                crate::callbacks::trigger_initial_load(&runtime_there);
                            }
                            // (A moment later: what Home has just been given would eat the start of the way there.)
                            let ui = ui.as_weak();
                            slint::Timer::single_shot(Duration::from_millis(50), move || {
                                if let Some(ui) = ui.upgrade() {
                                    ui.set_stremio_picker_busy(false);
                                    ui.set_stremio_picker_gate(false);
                                    ui.set_show_stremio_picker(false);
                                }
                            });
                        }
                        Err(why) => ui.set_stremio_picker_error(why.into()),
                    }
                });
                show(&ui, &runtime);
            });
        }
    });
    ui.on_stremio_profiles_wanted({
        let (ui, runtime) = (ui.as_weak(), runtime.clone());
        move || {
            fetch_pictures(ui.clone(), runtime.clone(), true);
            let (ui, runtime) = (ui.clone(), runtime.clone());
            tokio::spawn(async move {
                let _ = refresh(&ui, &runtime).await;
            });
        }
    });
    ui.on_stremio_profile_save({
        let (ui, runtime) = (ui.as_weak(), runtime.clone());
        move |id, name, avatar, change_pin, pin, copy_addons, manages_addons| {
            let form = Form {
                id: id.to_string(),
                name: name.to_string(),
                avatar: (avatar >= 0).then_some(avatar),
                pin: change_pin.then(|| pin.to_string()),
                copy_addons,
                manages_addons,
            };
            change(&ui, &runtime, move |key, account| {
                let before = account.person(&form.id);
                if before.is_none() && !form.id.is_empty() {
                    return Err("That profile is gone.".to_owned());
                }
                form.body(key, before)
            });
        }
    });
    ui.on_stremio_profile_remove({
        let (ui, runtime) = (ui.as_weak(), runtime.clone());
        move |id| {
            let id = id.to_string();
            change(&ui, &runtime, move |key, account| {
                if id == account.main {
                    return Err("The main profile can’t be deleted.".to_owned());
                }
                Ok(("premiumPrefs/deleteProfile", json!({"type": "DeleteProfile", "authKey": key, "profileId": id})))
            });
        }
    });
}

/// Changes something at Stremio, and shows the list as it is afterwards.
fn change(ui: &slint::Weak<MainWindow>, runtime: &App, body: impl FnOnce(&str, &Account) -> Result<(&'static str, Value), String> + Send + 'static) {
    let (ui, runtime) = (ui.clone(), runtime.clone());
    if let Some(ui) = ui.upgrade() {
        ui.set_stremio_picker_busy(true);
        ui.set_stremio_picker_error("".into());
    }
    tokio::spawn(async move {
        let result = async {
            let (key, account) = main_session(&runtime)?;
            let (path, body) = body(&key, &account)?;
            ask::<Value>(path, body).await.map_err(Trouble::words)?;
            refresh(&ui, &runtime).await.map_err(Trouble::words)
        }
        .await;
        on_screen(&ui, move |ui| {
            ui.set_stremio_picker_busy(false);
            match result {
                Ok(()) => ui.invoke_stremio_profile_saved(),
                Err(why) => ui.set_stremio_picker_error(why.into()),
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        let user: User = serde_json::from_value(json!({
            "_id": "b2", "parent_id": "a9", "email": "x@example.com", "premium_expire": "2999-01-01T00:00:00Z",
            "premiumPrefs": {"catalogWeights": {}, "userProfiles": {
                "c1": {"name": "Third", "hasPin": true, "canManageAddons": false, "avatar": 3},
                "a9": {"name": "Main", "hasPin": true, "gravatar": format!("https://gravatar.com/avatar/{}", "ab".repeat(32))},
                "b2": {"name": "Second"},
            }},
        }))
        .unwrap();
        Account::of(&user)
    }

    #[test]
    fn the_main_profile_comes_first() {
        let account = account();
        assert_eq!(account.main, "a9");
        assert_eq!(account.room, 6);
        assert_eq!(account.profiles.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Main", "Second", "Third"]);
        assert!(!account.profiles[2].manages_addons);
    }

    #[test]
    fn an_account_without_profiles() {
        let user: User = serde_json::from_value(json!({"_id": "a", "premium_expire": null, "premiumPrefs": null})).unwrap();
        let account = Account::of(&user);
        assert!(!account.several());
        assert_eq!((account.main.as_str(), account.room), ("a", 1));
    }

    #[test]
    fn pictures_only_from_where_they_belong() {
        let account = account();
        assert!(picture_link(&account.profiles[0]).unwrap().starts_with("https://gravatar.com/avatar/abab"));
        assert!(picture_link(&account.profiles[2]).unwrap().ends_with("avatar-3.png"));
        assert_eq!(gravatar_hash("https://evil.example/avatar/ab"), None);
        assert_eq!(gravatar_hash(&format!("https://notgravatar.com/avatar/{}", "ab".repeat(32))), None);
        assert_eq!(stremio_picture(12), None);
    }

    #[test]
    fn only_what_changed_is_sent() {
        let account = account();
        let mut form = Form { id: "a9".into(), name: "Main".into(), avatar: None, pin: None, copy_addons: false, manages_addons: true };
        let (path, body) = form.body("k", account.person("a9")).unwrap();
        assert_eq!(path, "premiumPrefs/updateProfile");
        for same in ["name", "pin", "canManageAddons", "avatar", "gravatarHash"] {
            assert!(body[same].is_null(), "{same}");
        }
        form.avatar = Some(5);
        form.pin = Some(String::new());
        let (_, body) = form.body("k", account.person("a9")).unwrap();
        assert_eq!((body["avatar"].as_i64(), body["gravatarHash"].as_str(), body["pin"].as_str()), (Some(5), Some(""), Some("")));
        form.pin = Some("12a4".into());
        assert!(form.body("k", account.person("a9")).is_err());
    }
}
