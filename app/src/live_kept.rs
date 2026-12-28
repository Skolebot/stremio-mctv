//! What somebody keeps of Live TV: favourite channels, which come first, and programmes to be
//! reminded of. A reminder comes while the app runs, also from beside the clock.

use std::{
    collections::BTreeSet,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::{Live, MainWindow, profiles};

const PLACE: &str = "live-kept";
/// So long before it begins.
const BEFORE: Duration = Duration::seconds(75);
/// The app was closed: one that has only just begun is still worth a word.
const LATE: Duration = Duration::minutes(10);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub channel: String,
    pub kind: String,
    pub name: String,
    pub title: String,
    pub from: DateTime<Utc>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    #[serde(skip)]
    who: String,
    favorites: BTreeSet<String>,
    reminders: Vec<Reminder>,
    /// Whose matches come first, and are reminded of.
    teams: BTreeSet<String>,
    /// Such a match that nobody wants to be reminded of after all.
    hushed: Vec<(String, DateTime<Utc>)>,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was kept for whoever this is.
pub async fn load(who: &str) {
    let text = match profiles::active_profile_id().await {
        Ok(local) => profiles::setting(&local, &format!("{PLACE}:{who}")).await.ok().flatten(),
        Err(_) => None,
    };
    let mut found: Kept = text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    who.clone_into(&mut found.who);
    *kept() = found;
}

fn save() {
    let (place, text) = {
        let kept = kept();
        let Ok(text) = serde_json::to_string(&*kept) else { return };
        (format!("{PLACE}:{}", kept.who), text)
    };
    tokio::spawn(async move {
        if let Ok(local) = profiles::active_profile_id().await
            && let Err(error) = profiles::set_setting(&local, &place, &text).await
        {
            tracing::warn!(%error, "could not keep favourite channels and reminders");
        }
    });
}

pub fn is_favorite(channel: &str) -> bool {
    kept().favorites.contains(channel)
}

pub fn toggle_favorite(channel: &str) {
    {
        let mut kept = kept();
        if !kept.favorites.remove(channel) {
            kept.favorites.insert(channel.to_owned());
        }
    }
    save();
}

pub fn teams() -> Vec<String> {
    kept().teams.iter().cloned().collect()
}

pub fn follows(team: &str) -> bool {
    kept().teams.contains(team)
}

pub fn toggle_team(team: &str) {
    {
        let mut kept = kept();
        if !kept.teams.remove(team) {
            kept.teams.insert(team.to_owned());
        }
    }
    save();
}

/// Matches of the teams that are followed: they're reminded of by themselves, unless somebody said no.
pub fn expect(matches: Vec<Reminder>) {
    let changed = {
        let mut kept = kept();
        let now = Utc::now();
        kept.hushed.retain(|(_, from)| *from > now);
        let new: Vec<_> = matches
            .into_iter()
            .filter(|one| one.from > now && !kept.hushed.contains(&(one.channel.clone(), one.from)) && !kept.reminders.iter().any(|other| other.from == one.from && (other.channel == one.channel || other.title == one.title)))
            .collect();
        kept.reminders.extend(new.iter().cloned());
        !new.is_empty()
    };
    if changed {
        save();
    }
}

pub fn is_reminded(channel: &str, from: DateTime<Utc>) -> bool {
    kept().reminders.iter().any(|reminder| reminder.channel == channel && reminder.from == from)
}

pub fn toggle_reminder(reminder: Reminder) {
    {
        let mut kept = kept();
        let before = kept.reminders.len();
        kept.reminders.retain(|other| other.channel != reminder.channel || other.from != reminder.from);
        if kept.reminders.len() == before {
            kept.hushed.retain(|(channel, from)| *channel != reminder.channel || *from != reminder.from);
            kept.reminders.push(reminder);
        } else {
            kept.hushed.push((reminder.channel, reminder.from));
        }
    }
    save();
}

/// Takes out what is due, and what nobody was there for.
fn due(reminders: &mut Vec<Reminder>, now: DateTime<Utc>) -> Option<Reminder> {
    let (soon, later): (Vec<_>, Vec<_>) = reminders.drain(..).partition(|reminder| reminder.from - BEFORE <= now);
    *reminders = later;
    soon.into_iter().filter(|reminder| now - reminder.from < LATE).max_by_key(|reminder| reminder.from)
}

/// Looks whether something begins. (Every half minute.)
pub fn look(ui: &MainWindow) {
    let (found, changed) = {
        let mut kept = kept();
        let before = kept.reminders.len();
        let found = due(&mut kept.reminders, Utc::now());
        (found, kept.reminders.len() != before)
    };
    if changed {
        save();
    }
    let Some(found) = found else { return };
    tracing::info!("a programme somebody wanted to be reminded of begins");
    let live = ui.global::<Live>();
    live.set_due_title(found.title.into());
    live.set_due_channel(found.name.into());
    live.set_due_id(found.channel.into());
    live.set_due_kind(found.kind.into());
    live.set_due_time(found.from.with_timezone(&chrono::Local).format("%H:%M").to_string().into());
    live.set_due(true);
    if ui.global::<crate::Shown>().get_away() {
        crate::tray::show_window(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_comes_just_before_and_only_once() {
        let now = Utc::now();
        let one = |title: &str, minutes: i64| Reminder {
            channel: "a".into(),
            kind: "tv".into(),
            name: "A".into(),
            title: title.into(),
            from: now + Duration::minutes(minutes),
        };
        let mut all = vec![one("long ago", -90), one("now", 1), one("later", 30)];
        assert_eq!(due(&mut all, now).map(|reminder| reminder.title).as_deref(), Some("now"));
        assert_eq!(all.len(), 1);
        assert_eq!(due(&mut all, now), None);
        assert_eq!(due(&mut vec![one("just begun", -4)], now).map(|r| r.title).as_deref(), Some("just begun"));
    }
}
