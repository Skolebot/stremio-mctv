//! The profiles of a Stremio account, the ones Stremio's own apps show: each is an account of its own, with its
//! add-ons, library and history, that the main one can open. (As `app/src/stremio_profiles.rs` of the PC app does it.)

use crate::{app, core, env::{self, TvEnv}, friends, rows_order};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use stremio_core::{
    constants::API_URL,
    types::{
        api::{APIResult, FetchRequestParams, fetch_api},
        library::LibraryItem,
        profile::Settings,
    },
};
use tokio::sync::oneshot;

/// How many pictures Stremio has to choose from.
pub const PICTURES: i32 = 12;

/// What is kept for the next start, in the app's own place, where no other app can look.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Kept {
    /// The main account's key, while another profile is open.
    main_key: Option<String>,
    account: Option<Account>,
    settings: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Account {
    pub main: String,
    /// How many profiles it may have.
    pub room: usize,
    pub people: Vec<Person>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub has_pin: bool,
    pub manages_addons: bool,
    pub locked: bool,
    pub avatar: Option<i32>,
    pub gravatar: Option<String>,
}

type Opening = Option<(String, oneshot::Sender<Result<(), String>>)>;
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static OPENING: Mutex<Opening> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Kept>> {
    let mut kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if kept.is_none() {
        *kept = Some(std::fs::read(file()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default());
    }
    kept
}

fn file() -> std::path::PathBuf {
    env::home().join("profiles.json")
}

fn look<T>(at: impl FnOnce(&Kept) -> T) -> T {
    at(kept().as_ref().expect("read first"))
}

fn change_kept(change: impl FnOnce(&mut Kept)) -> bool {
    let mut kept = kept();
    let kept = kept.as_mut().expect("read first");
    change(kept);
    serde_json::to_vec(kept).is_ok_and(|bytes| env::write_whole(&file(), &bytes).is_ok())
}

pub fn account() -> Option<Account> {
    look(|kept| kept.account.clone())
}

/// Another one can be opened: it is the main one that is here, or its key is.
pub fn can_switch() -> bool {
    let here = here().map(|(id, _)| id).unwrap_or_default();
    look(|kept| kept.account.as_ref().is_some_and(|account| account.several() && (here == account.main || kept.main_key.is_some())))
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
    user_profiles: Option<HashMap<String, Theirs>>,
    #[serde(default)]
    catalog_weights: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Theirs {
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

pub const NO_INTERNET: &str = "Can’t reach Stremio. Check your internet connection.";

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

async fn ask<T: for<'de> Deserialize<'de> + Send + 'static>(path: &'static str, body: Value) -> Result<T, String> {
    match fetch_api::<TvEnv, _, _, T>(&Ask { path, body }).await {
        Ok(APIResult::Ok(answer)) => Ok(answer),
        Ok(APIResult::Err(error)) => Err(match error.message.as_str() {
            "Incorrect PIN." => "That PIN isn’t right.".to_owned(),
            "Session does not exist" => "You’ve been signed out. Please sign in again.".to_owned(),
            message => message.to_owned(),
        }),
        Err(_) => Err(NO_INTERNET.to_owned()),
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
            .map(|(id, theirs)| Person {
                id: id.clone(),
                name: theirs.name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| "Profile".to_owned()),
                has_pin: theirs.has_pin.unwrap_or(false),
                manages_addons: theirs.can_manage_addons.unwrap_or(true),
                locked: theirs.locked.unwrap_or(false),
                avatar: theirs.avatar,
                gravatar: theirs.gravatar.clone(),
            })
            .collect();
        // As in Stremio's own apps: the main one first, then in the order they were made.
        people.sort_by_key(|person| (person.id != main, person.id.clone()));
        let supporter = user.premium_expire.is_some_and(|until| until > chrono::Utc::now());
        let room = user.features.as_ref().map_or(if supporter { 6 } else { 1 }, |features| features.profiles);
        Self { main, room, people }
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|person| person.id == id)
    }

    /// Are there several to choose from?
    pub fn several(&self) -> bool {
        self.people.len() > 1
    }
}

impl Person {
    pub fn picture(&self) -> String {
        let own = self.gravatar.as_deref().and_then(gravatar_hash);
        own.map(|hash| format!("https://gravatar.com/avatar/{hash}?s=512&r=g&d=404")).or_else(|| stremio_picture(self.avatar?)).unwrap_or_default()
    }
}

pub fn stremio_picture(number: i32) -> Option<String> {
    (0..PICTURES).contains(&number).then(|| format!("https://www.stremio.com/images/avatars/avatar-{number}.png"))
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

/// Who is signed in: the account's number and its key.
pub fn here() -> Option<(String, String)> {
    core::read(|tv| tv.ctx.profile.auth.as_ref().map(|auth| (auth.user.id.to_string(), auth.key.to_string()))).flatten()
}

/// Asks Stremio for the list. The main account's key sees it all.
async fn refresh() -> Result<(), String> {
    let Some((id, own_key)) = here() else { return Ok(()) };
    let main_key = look(|kept| kept.main_key.clone());
    let own = main_key.is_none();
    let key = main_key.unwrap_or(own_key);
    let user: User = ask("getUser", json!({"type": "GetUser", "authKey": key})).await?;
    let account = Account::of(&user);
    tracing::info!(profiles = account.people.len(), room = account.room, "Stremio profiles");
    change_kept(|kept| kept.account = Some(account));
    app::later(|tv| tv.people_came());
    env::spawn(friends::share());
    // The rows are the open profile's: with the main key, the answer was about the main one.
    if own { rows_of(&id, user).await } else { env::spawn(rows()) }
    Ok(())
}

/// How the open profile wants its Home. (Asked with its own key.)
pub async fn rows() {
    let Some((id, key)) = here() else { return };
    if let Ok(user) = ask::<User>("getUser", json!({"type": "GetUser", "authKey": key})).await {
        rows_of(&id, user).await;
    }
}

async fn rows_of(id: &str, user: User) {
    let supporter = user.premium_expire.is_some_and(|until| until > chrono::Utc::now());
    let shared = user.features.as_ref().map_or(supporter, |features| features.catalog_weights);
    let addons = core::read(|tv| tv.ctx.profile.addons.clone()).unwrap_or_default();
    if rows_order::heard(id, user.premium_prefs.and_then(|prefs| prefs.catalog_weights), shared, &addons).await {
        app::later(|tv| tv.rows_moved());
    }
}

/// Keeps the order of Home's rows in the account, for the profile that is open.
pub async fn save_weights(weights: Value) -> Result<(), String> {
    let (_, key) = here().ok_or("Sign in to Stremio first.")?;
    ask::<Value>("premiumPrefs/saveCatalogWeights", json!({"type": "SaveCatalogWeights", "authKey": key, "catalogWeights": weights})).await.map(drop)
}

/// Everybody on the account that is signed in, and the main one's key. (Nothing before that's known.)
pub fn main_account() -> Option<(BTreeSet<String>, String)> {
    let (here, own_key) = here()?;
    look(|kept| {
        let account = kept.account.as_ref()?;
        let key = kept.main_key.clone().or_else(|| (here == account.main).then_some(own_key))?;
        Some((account.people.iter().map(|person| person.id.clone()).chain([account.main.clone()]).collect(), key))
    })
}

/// The title of one entry in an account's library.
pub async fn library_entry(key: &str, id: &str) -> Result<Option<String>, String> {
    let found: Vec<Value> = ask("datastoreGet", json!({"authKey": key, "collection": "libraryItem", "ids": [id], "all": false})).await?;
    Ok(found.iter().find(|entry| entry["_id"] == id).and_then(|entry| entry["name"].as_str()).map(str::to_owned))
}

pub async fn save_library_entry(key: &str, entry: &LibraryItem) -> Result<(), String> {
    ask::<Value>("datastorePut", json!({"authKey": key, "collection": "libraryItem", "changes": [entry]})).await.map(drop)
}

/// At the start: whether somebody has to say first who is watching.
pub fn start() -> bool {
    let Some((id, _)) = here() else {
        change_kept(|kept| (kept.account, kept.main_key) = (None, None));
        return false;
    };
    let known = account();
    let gate = known.as_ref().is_some_and(|account| account.several() && account.person(&id).is_some());
    let first = known.is_none();
    env::spawn(async move {
        match refresh().await {
            // Signed in since before the app knew profiles: here they are.
            Ok(()) if first && account().is_some_and(|account| account.several()) => app::later(|tv| tv.ask_who(true)),
            Ok(()) => {}
            Err(why) => tracing::warn!(why, "the Stremio profiles aren’t known"),
        }
    });
    gate
}

/// The list as it is now, when somebody looks at it.
pub fn look_again() {
    env::spawn(async {
        let _ = refresh().await;
    });
}

/// The core says that somebody is signed in. A new account perhaps has profiles of its own.
pub fn signed_in(token: Option<&str>) {
    let ours = OPENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take_if(|(key, _)| Some(key.as_str()) == token);
    if let Some((_, done)) = ours {
        let _ = done.send(Ok(()));
        return;
    }
    env::spawn(async {
        change_kept(|kept| *kept = Kept::default());
        if refresh().await.is_ok() && account().is_some_and(|account| account.several()) {
            app::later(|tv| tv.ask_who(true));
        }
    });
}

pub fn not_signed_in(token: Option<&str>) {
    let ours = OPENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take_if(|(key, _)| Some(key.as_str()) == token);
    if let Some((_, done)) = ours {
        let _ = done.send(Err("Stremio didn’t open it. Try again.".to_owned()));
    }
}

/// The main account was only put aside: it is signed out as well.
pub fn signed_out() {
    let main_key = look(|kept| kept.main_key.clone());
    change_kept(|kept| *kept = Kept::default());
    if let Some(key) = main_key {
        env::spawn(async move {
            let _ = ask::<Value>("logout", json!({"type": "Logout", "authKey": key})).await;
        });
    }
}

/// Opens a profile. True when it is another one than before.
pub async fn open(id: &str, pin: &str) -> Result<bool, String> {
    let (here, own_key) = here().ok_or("Sign in to Stremio first.")?;
    let (account, main_key) = look(|kept| (kept.account.clone(), kept.main_key.clone()));
    let account = account.ok_or("The profiles aren’t known yet. Try again in a moment.")?;
    let person = account.person(id).ok_or("That profile is gone.")?;
    if person.id == here && !person.has_pin {
        return Ok(false);
    }
    let key = main_key.or_else(|| (here == account.main).then(|| own_key.clone())).ok_or("Sign in with the main account to switch.")?;
    let session: Session = ask("premiumPrefs/authenticateProfile", json!({"type": "AuthenticateProfile", "authKey": key, "profileId": id, "pin": pin})).await?;
    if person.id == here {
        return Ok(false);
    }
    // Each keeps the settings it had on this TV; a new one begins with those that are here.
    let now = core::read(|tv| tv.ctx.profile.settings.clone());
    let next = look(|kept| kept.settings.get(id).cloned()).and_then(|value| serde_json::from_value::<Settings>(value).ok()).or(now.clone());
    // The main key first: with a profile open and the key lost there would be no way back.
    let next_main = (id != account.main).then_some(key);
    let done = change_kept(|kept| {
        if let Some(value) = now.and_then(|now| serde_json::to_value(now).ok()) {
            kept.settings.insert(here.clone(), value);
        }
        if next_main.is_some() {
            kept.main_key.clone_from(&next_main);
        }
    });
    if !done {
        return Err("Couldn’t save it. Is the TV’s storage full?".to_owned());
    }
    let (done, wait) = oneshot::channel();
    env::open_session(&session.auth_key, session.user);
    *OPENING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((session.auth_key.clone(), done));
    core::sign_in(session.auth_key);
    match tokio::time::timeout(Duration::from_secs(45), wait).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(why))) => return Err(why),
        _ => return Err("It took too long. Try again.".to_owned()),
    }
    change_kept(|kept| kept.main_key = next_main);
    if let Some(settings) = next {
        core::set(settings);
    }
    Ok(true)
}

/// A profile as it is typed in: new without a number.
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub id: String,
    pub name: String,
    pub avatar: Option<i32>,
    /// None: as it was. Empty: none any more.
    pub pin: Option<String>,
    pub manages_addons: bool,
}

impl Form {
    fn body(&self, key: &str, before: Option<&Person>) -> Result<(&'static str, Value), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the profile a name.".to_owned());
        }
        let Some(before) = before else {
            return Ok(("premiumPrefs/createProfile", json!({
                "type": "CreateProfile", "authKey": key, "name": name, "cloneAddons": true,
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

/// Changes one at Stremio (`gone`: deletes it), and reads the list as it is afterwards.
pub async fn save(form: &Form, gone: bool) -> Result<(), String> {
    let (here, key) = here().ok_or("Sign in to Stremio first.")?;
    let account = account().ok_or("The profiles aren’t known yet. Try again in a moment.")?;
    if here != account.main {
        return Err("Only the main profile can change them.".to_owned());
    }
    let before = account.person(&form.id);
    if before.is_none() && !form.id.is_empty() {
        return Err("That profile is gone.".to_owned());
    }
    let (path, body) = match gone {
        true if form.id == account.main => return Err("The main profile can’t be deleted.".to_owned()),
        true => ("premiumPrefs/deleteProfile", json!({"type": "DeleteProfile", "authKey": key, "profileId": form.id})),
        false => form.body(&key, before)?,
    };
    ask::<Value>(path, body).await?;
    refresh().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_profile_comes_first_and_only_changes_are_sent() {
        let user: User = serde_json::from_value(json!({
            "_id": "b2", "parent_id": "a9", "email": "x@example.com", "premium_expire": "2999-01-01T00:00:00Z",
            "premiumPrefs": {"userProfiles": {"c1": {"name": "Third", "hasPin": true, "canManageAddons": false, "avatar": 3}, "a9": {"name": "Main"}, "b2": {"name": "Second"}}},
        }))
        .unwrap();
        let account = Account::of(&user);
        assert_eq!((account.main.as_str(), account.room), ("a9", 6));
        assert_eq!(account.people.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Main", "Second", "Third"]);
        let form = Form { id: "c1".into(), name: "Third".into(), avatar: Some(3), pin: Some(String::new()), manages_addons: false };
        let (path, body) = form.body("key", account.person("c1")).unwrap();
        assert_eq!(path, "premiumPrefs/updateProfile");
        assert_eq!((&body["name"], &body["avatar"], &body["pin"], &body["canManageAddons"]), (&Value::Null, &Value::Null, &json!(""), &Value::Null));
        assert!(Form::default().body("key", None).is_err());
    }

    #[test]
    fn only_gravatars_own_pictures() {
        let hash = "ab".repeat(32);
        assert_eq!(gravatar_hash(&format!("https://gravatar.com/avatar/{hash}.jpg")), Some(hash.clone()));
        assert_eq!(gravatar_hash(&format!("https://gravatar.com.example/avatar/{hash}")), None);
        assert_eq!(gravatar_hash(&format!("http://gravatar.com/avatar/{hash}")), None);
    }
}

// As the PC app's parts ask for what is kept (`app/src/profiles.rs`), for those that are used here too. There is only one
// place for everybody on a television: whose it is stands in the name.

pub struct Here;

pub async fn active_profile_id() -> Result<Here, std::convert::Infallible> {
    Ok(Here)
}

pub async fn setting(_: &Here, key: &str) -> std::io::Result<Option<String>> {
    Ok(crate::store::text(key))
}

pub async fn set_setting(_: &Here, key: &str, value: &str) -> std::io::Result<()> {
    crate::store::put_text(key, value)
}
