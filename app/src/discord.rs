use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

const DISCORD_APP_ID: &str = "1452620752263319665";
const INITIAL_RETRY_DELAY: Duration = Duration::from_secs(2);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// How long a paused film stays on the profile.
const PAUSED_SHOWN: Duration = Duration::from_secs(180);

/// What friends see. The app itself is never named: the film or the show
/// stands where Discord has the program's name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watching {
    pub title: String,
    /// "Season 4, Episode 7"
    pub place: Option<String>,
    pub episode: Option<String>,
    pub image: Option<String>,
    /// Its page on IMDb.
    pub link: Option<String>,
    pub paused: bool,
    pub start_timestamp: Option<i64>,
    pub end_timestamp: Option<i64>,
}

impl Watching {
    /// The two lines under the name. Where Discord won't take our name for the
    /// first line, the title has to be in them.
    fn lines(&self, named: bool) -> (Option<String>, Option<String>) {
        let place = match (&self.place, self.paused) {
            (Some(place), true) => Some(format!("{place} · Paused")),
            (None, true) => Some("Paused".to_owned()),
            (place, false) => place.clone(),
        };
        let (first, second) = if named {
            match &self.episode {
                Some(episode) => (Some(episode.clone()), place),
                None => (place, None),
            }
        } else {
            let rest = [place, self.episode.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            (Some(self.title.clone()), Some(rest))
        };
        (first.and_then(fitting), second.and_then(fitting))
    }
}

/// Discord takes two to 128 characters, and drops everything otherwise.
fn fitting(text: String) -> Option<String> {
    let text = text.trim();
    match text.chars().count() {
        0 | 1 => None,
        2..=128 => Some(text.to_owned()),
        _ => Some(text.chars().take(127).chain(['…']).collect()),
    }
}

enum DiscordCommand {
    Connect,
    Disconnect,
    SetActivity(Watching),
    ClearActivity,
}

struct DiscordWorker {
    client: Option<DiscordIpcClient>,
    enabled: bool,
    desired_activity: Option<Watching>,
    next_retry_at: Instant,
    retry_delay: Duration,
    /// Whether Discord shows the name we give; asked once for each connection.
    named: Option<bool>,
    /// When a paused film goes away; none once it has.
    hide_at: Option<Instant>,
    hidden: bool,
}

fn name_taken(answer: &serde_json::Value, watching: &Watching) -> bool {
    let name = answer.pointer("/data/name").and_then(|name| name.as_str());
    name.is_some() && name == fitting(watching.title.clone()).as_deref()
}

fn payload(watching: &Watching, named: bool) -> activity::Activity<'_> {
    let mut payload = activity::Activity::new()
        .activity_type(activity::ActivityType::Watching)
        // The line in the list of friends.
        .status_display_type(if named {
            activity::StatusDisplayType::Name
        } else {
            activity::StatusDisplayType::Details
        });
    if named && let Some(title) = fitting(watching.title.clone()) {
        payload = payload.name(title);
    }
    let (details, state) = watching.lines(named);
    let has_details = details.is_some();
    if let Some(details) = details {
        payload = payload.details(details);
    }
    if let Some(state) = state {
        payload = payload.state(state);
    }
    if let Some(link) = watching.link.as_deref().filter(|_| has_details) {
        payload = payload.details_url(link);
    }
    if let Some(image) = watching.image.as_deref() {
        let mut assets = activity::Assets::new().large_image(image);
        if let Some(title) = fitting(watching.title.clone()) {
            assets = assets.large_text(title);
        }
        if let Some(link) = watching.link.as_deref() {
            assets = assets.large_url(link);
        }
        payload = payload.assets(assets);
    }
    let timestamps = match (watching.start_timestamp, watching.end_timestamp) {
        (Some(start), Some(end)) => Some(activity::Timestamps::new().start(start).end(end)),
        (Some(start), None) => Some(activity::Timestamps::new().start(start)),
        (None, Some(end)) => Some(activity::Timestamps::new().end(end)),
        (None, None) => None,
    };
    if let Some(timestamps) = timestamps {
        payload = payload.timestamps(timestamps);
    }
    payload
}

impl DiscordWorker {
    fn new() -> Self {
        Self {
            client: None,
            enabled: false,
            desired_activity: None,
            next_retry_at: Instant::now(),
            retry_delay: INITIAL_RETRY_DELAY,
            named: None,
            hide_at: None,
            hidden: false,
        }
    }

    fn handle(&mut self, command: DiscordCommand) {
        match command {
            DiscordCommand::Connect => {
                let was_enabled = self.enabled;
                self.enabled = true;
                if !was_enabled {
                    self.next_retry_at = Instant::now();
                }
                self.connect_if_due(!was_enabled);
            }
            DiscordCommand::Disconnect => self.disconnect(),
            DiscordCommand::SetActivity(activity) => {
                if activity.paused {
                    if self.hidden {
                        return;
                    }
                    self.hide_at
                        .get_or_insert_with(|| Instant::now() + PAUSED_SHOWN);
                } else {
                    self.hide_at = None;
                    self.hidden = false;
                }
                self.desired_activity = Some(activity.clone());
                if self.client.is_some() {
                    self.publish_activity(&activity);
                } else {
                    // A media, pause, or resume transition is also a reconnect
                    // opportunity. The deadline prevents rapid state bursts from
                    // hammering Discord's IPC endpoint.
                    self.connect_if_due(false);
                }
            }
            DiscordCommand::ClearActivity => {
                self.hide_at = None;
                self.hidden = false;
                self.clear();
            }
        }
    }

    fn clear(&mut self) {
        self.desired_activity = None;
        let Some(current_client) = self.client.as_mut() else {
            return;
        };
        if let Err(error) = current_client.clear_activity() {
            tracing::error!(%error, "Discord RPC clear activity failed");
            self.mark_connection_lost();
        }
    }

    fn hide_if_due(&mut self) {
        if self.hide_at.is_some_and(|at| at <= Instant::now()) {
            self.hide_at = None;
            self.hidden = true;
            self.clear();
        }
    }

    fn retry_wait(&self) -> Option<Duration> {
        let retry = (self.enabled && self.client.is_none()).then_some(self.next_retry_at);
        retry
            .into_iter()
            .chain(self.hide_at)
            .min()
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    fn connect_if_due(&mut self, force: bool) {
        if !self.enabled || self.client.is_some() {
            return;
        }
        if !force && Instant::now() < self.next_retry_at {
            return;
        }

        let mut next_client = DiscordIpcClient::new(DISCORD_APP_ID);
        match next_client.connect() {
            Ok(()) => {
                tracing::info!("Discord RPC connected successfully");
                self.client = Some(next_client);
                self.named = None;
                self.retry_delay = INITIAL_RETRY_DELAY;
                self.next_retry_at = Instant::now();
                if let Some(activity) = self.desired_activity.clone() {
                    self.publish_activity(&activity);
                }
            }
            Err(error) => {
                let retry_delay = self.schedule_retry();
                tracing::warn!(
                    %error,
                    retry_in_seconds = retry_delay.as_secs(),
                    "Discord RPC connection unavailable; retry scheduled"
                );
            }
        }
    }

    fn publish_activity(&mut self, watching: &Watching) {
        // The first time it's tried with the title as the name, and Discord's
        // answer says whether that's what it shows.
        let named = self.named.unwrap_or(true);
        let Some(client) = self.client.as_mut() else {
            return;
        };
        if let Err(error) = client.set_activity(payload(watching, named)) {
            tracing::error!(%error, "Discord RPC set activity failed");
            self.mark_connection_lost();
            return;
        }
        if self.named.is_none() {
            match client.recv() {
                Ok((_, answer)) => {
                    let taken = name_taken(&answer, watching);
                    tracing::info!(taken, "Discord answered whether it shows the title as the name");
                    self.named = Some(taken);
                    if !taken {
                        self.publish_activity(watching);
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "Discord RPC gave no answer");
                    self.mark_connection_lost();
                }
            }
        }
    }

    fn mark_connection_lost(&mut self) {
        self.client = None;
        self.schedule_retry();
    }

    fn schedule_retry(&mut self) -> Duration {
        let delay = self.retry_delay;
        self.next_retry_at = Instant::now() + delay;
        self.retry_delay = self.retry_delay.saturating_mul(2).min(MAX_RETRY_DELAY);
        delay
    }

    fn disconnect(&mut self) {
        self.enabled = false;
        self.desired_activity = None;
        self.hide_at = None;
        self.hidden = false;
        self.retry_delay = INITIAL_RETRY_DELAY;
        self.next_retry_at = Instant::now();
        if let Some(mut current_client) = self.client.take() {
            tracing::info!("Discord RPC disconnecting");
            if let Err(error) = current_client.close() {
                tracing::error!(%error, "Discord RPC disconnect failed");
            }
        }
    }
}

pub struct DiscordRpc {
    commands: Sender<DiscordCommand>,
}

impl Default for DiscordRpc {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordRpc {
    pub fn new() -> Self {
        let (commands, receiver) = mpsc::channel();

        std::thread::spawn(move || {
            let mut worker = DiscordWorker::new();
            loop {
                let command = match worker.retry_wait() {
                    Some(wait) => match receiver.recv_timeout(wait) {
                        Ok(command) => Some(command),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    },
                    None => match receiver.recv() {
                        Ok(command) => Some(command),
                        Err(_) => break,
                    },
                };
                if let Some(command) = command {
                    worker.handle(command);
                }
                worker.hide_if_due();
                worker.connect_if_due(false);
            }
            worker.disconnect();
        });

        Self { commands }
    }

    pub fn connect(&self) -> Result<(), String> {
        self.send(DiscordCommand::Connect)
    }

    pub fn disconnect(&self) -> Result<(), String> {
        self.send(DiscordCommand::Disconnect)
    }

    pub fn set_activity(&self, watching: Watching) -> Result<(), String> {
        self.send(DiscordCommand::SetActivity(watching))
    }

    pub fn clear_activity(&self) -> Result<(), String> {
        self.send(DiscordCommand::ClearActivity)
    }

    fn send(&self, command: DiscordCommand) -> Result<(), String> {
        self.commands
            .send(command)
            .map_err(|e| format!("Failed to send Discord command: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode() -> Watching {
        Watching {
            title: "Midnight Ferry".into(),
            place: Some("Season 4, Episode 7".into()),
            episode: Some("Low Water".into()),
            image: Some("https://example.com/p.jpg".into()),
            link: Some("https://www.imdb.com/title/tt1/".into()),
            ..Watching::default()
        }
    }

    #[test]
    fn the_title_stands_for_the_app() {
        let sent = serde_json::to_value(payload(&episode(), true)).unwrap();
        assert_eq!(sent["name"], "Midnight Ferry");
        assert_eq!(sent["details"], "Low Water");
        assert_eq!(sent["state"], "Season 4, Episode 7");
        for named in [true, false] {
            let sent = serde_json::to_string(&payload(&episode(), named)).unwrap();
            assert!(!sent.to_lowercase().contains("stremio"));
        }
    }

    #[test]
    fn without_a_name_the_title_is_in_the_lines() {
        let watching = Watching { paused: true, ..episode() };
        assert_eq!(
            watching.lines(false),
            (
                Some("Midnight Ferry".into()),
                Some("Season 4, Episode 7 · Paused · Low Water".into())
            )
        );
        let film = Watching { title: "Up".into(), ..Watching::default() };
        assert_eq!(film.lines(true), (None, None));
        assert_eq!(film.lines(false), (Some("Up".into()), None));
    }

    #[test]
    fn long_and_tiny_texts_fit() {
        assert_eq!(fitting("x".into()), None);
        assert_eq!(fitting("é".repeat(200)).unwrap().chars().count(), 128);
    }
}
