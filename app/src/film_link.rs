//! Most add-ons give links of their own, that ask the debrid service for the film and send on to
//! it. FFmpeg goes back to such a link with every jump: three times while a film begins, and
//! three more for the timeline's pictures. Every time takes a while, and the service soon has
//! enough of it ("too many requests"). So MPV gets a link to this computer in its place. Here the
//! add-on is asked once, and whoever comes is sent on to the film itself.

use std::{
    collections::VecDeque,
    net::Ipv4Addr,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use playback_mpv::STAND_IN;
use reqwest::{Client, header, redirect};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use url::Url;

/// How long a film's own link holds: hours, as a rule, but not for ever.
const HOLDS: Duration = Duration::from_secs(45 * 60);
/// For the next episode, asked for while the one before it ends.
const HOLDS_UNUSED: Duration = Duration::from_secs(10 * 60);
/// A little less than MPV has.
const PATIENCE: Duration = Duration::from_secs(18);
const HOPS: usize = 6;
/// Asked for the same part twice in this time, a film wasn't to be had where it was said to be.
const AGAIN: Duration = Duration::from_secs(3);
/// But a link this young can't be too old.
const FRESH: Duration = Duration::from_secs(30);
/// The one that's on, the next one, and a few that were tried.
const KEPT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Answer {
    There(String),
    /// A server on the way says no: 404, 429.
    No(u16),
}

struct Found {
    answer: Answer,
    at: Instant,
    /// The part of the film that was asked for last.
    last: (String, Instant),
}

struct Film {
    id: String,
    link: String,
    /// Whoever comes second waits for the first one's answer.
    found: tokio::sync::Mutex<Option<Found>>,
    /// Found for later, and nobody has played it yet.
    unused: Mutex<bool>,
}

impl Film {
    fn new(link: &str) -> Arc<Self> {
        Arc::new(Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            link: link.to_owned(),
            found: tokio::sync::Mutex::default(),
            unused: Mutex::default(),
        })
    }

    /// Where to go for that part of it.
    async fn place(&self, part: &str) -> Answer {
        let mut found = self.found.lock().await;
        let asked = Instant::now();
        if let Some(found) = &mut *found
            && let Answer::There(place) = &found.answer
        {
            let (before, when) = std::mem::replace(&mut found.last, (part.to_owned(), asked));
            let ran_out = before == part
                && when.elapsed() < AGAIN
                && found.at.elapsed() > FRESH
                && *place != self.link;
            if found.at.elapsed() < HOLDS && !ran_out {
                return found.answer.clone();
            }
        }
        let answer = ask(&self.link).await;
        // Without the links: they can hold the person's key.
        tracing::info!(
            leads_on = matches!(&answer, Answer::There(place) if *place != self.link),
            no = if let Answer::No(status) = answer { status } else { 0 },
            elapsed_ms = asked.elapsed().as_millis(),
            "asked a source for its film"
        );
        let at = Instant::now();
        *found = Some(Found { answer: answer.clone(), at, last: (part.to_owned(), at) });
        answer
    }
}

static FILMS: Mutex<VecDeque<Arc<Film>>> = Mutex::new(VecDeque::new());
static PORT: OnceLock<u16> = OnceLock::new();
/// MPV can't get here on this computer: a firewall, or a proxy for everything.
static SHUT: AtomicBool = AtomicBool::new(false);

fn films() -> MutexGuard<'static, VecDeque<Arc<Film>>> {
    FILMS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn known(link: &str) -> Option<Arc<Film>> {
    films().iter().find(|film| film.link == link).cloned()
}

/// Nothing found for it so far counts any more.
fn anew(link: &str) -> Arc<Film> {
    let film = Film::new(link);
    let mut films = films();
    films.retain(|film| film.link != link);
    films.push_front(film.clone());
    films.truncate(KEPT);
    film
}

/// Begins to listen, on this computer only. Without it MPV gets the add-ons' own links.
pub(crate) async fn listen() {
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await {
        Ok(listener) => listener,
        Err(error) => return tracing::warn!(%error, "nobody can stand in for add-ons' links"),
    };
    let Ok(at) = listener.local_addr() else { return };
    let _ = PORT.set(at.port());
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(async move {
                    if let Err(error) = send_on(stream).await {
                        tracing::debug!(%error, "somebody left before he was sent on");
                    }
                });
            }
            Err(error) => {
                tracing::warn!(%error, "couldn't let somebody in");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

fn stands_in(link: &str) -> Option<u16> {
    let port = *PORT.get()?;
    (!SHUT.load(Ordering::Relaxed) && playback_mpv::opens_by_itself(link)).then_some(port)
}

/// What MPV gets for a film that begins.
pub(crate) fn for_mpv(link: &str) -> String {
    let Some(port) = stands_in(link) else {
        return link.to_owned();
    };
    // What was found for it counts only when it was found for now.
    let film = known(link)
        .filter(|film| std::mem::take(&mut *film.unused.lock().unwrap_or_else(PoisonError::into_inner)))
        .unwrap_or_else(|| anew(link));
    // With its own name at the end, for add-ons that look for subtitles.
    let path = link.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().filter(|name| name.len() < 300).unwrap_or_default();
    format!("http://127.0.0.1:{port}/{STAND_IN}{}/{name}", film.id)
}

/// Whether a source sent on to its film. Then it may be the film's own link that didn't work.
pub(crate) fn led_on(link: &str) -> bool {
    known(link).is_some_and(|film| {
        film.found.try_lock().is_ok_and(|found| {
            let answer = found.as_ref().map(|found| &found.answer);
            matches!(answer, Some(Answer::There(place)) if *place != film.link)
        })
    })
}

/// What MPV gets for a second try, when the first came to nothing. `came`: the film was on.
pub(crate) fn once_more(link: &str, came: bool) -> String {
    let nobody_asked = known(link)
        .is_some_and(|film| film.found.try_lock().is_ok_and(|found| found.is_none()));
    if nobody_asked {
        tracing::warn!("MPV doesn't get to where it's sent on: add-ons' own links from now on");
        SHUT.store(true, Ordering::Relaxed);
    }
    // One that did send on to a film may want to be asked by MPV itself, every time.
    if came || !led_on(link) { for_mpv(link) } else { link.to_owned() }
}

/// Finds a film and reads its beginning: whether it could play right now.
pub(crate) async fn is_there(link: &str) -> bool {
    let film = match known(link) {
        Some(film) => film,
        None => {
            let film = anew(link);
            *film.unused.lock().unwrap_or_else(PoisonError::into_inner) = true;
            film
        }
    };
    let Answer::There(place) = film.place("").await else { return false };
    crate::film_parts::begins(&place).await
}

/// Finds a film before it's wanted: the next episode, while this one ends.
pub(crate) async fn find(link: &str) {
    if stands_in(link).is_none() || known(link).is_some() {
        return;
    }
    let film = anew(link);
    let unused = |yes| *film.unused.lock().unwrap_or_else(PoisonError::into_inner) = yes;
    unused(true);
    film.place("").await;
    tokio::time::sleep(HOLDS_UNUSED).await;
    unused(false);
}

/// Asks as FFmpeg does, until nobody sends on any more. Whatever isn't clear stays as it was,
/// for MPV to try.
async fn ask(link: &str) -> Answer {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("libmpv")
            .redirect(redirect::Policy::none())
            .http1_only()
            .no_proxy()
            .danger_accept_invalid_certs(true)
            .pool_max_idle_per_host(0)
            .build()
            .ok()
    });
    let as_it_was = || Answer::There(link.to_owned());
    let (Some(client), Ok(mut place)) = (client, Url::parse(link)) else {
        return as_it_was();
    };
    let began = Instant::now();
    for hop in 0..HOPS {
        let asked = client.get(place.clone()).header(header::RANGE, "bytes=0-0").send();
        let left = PATIENCE.saturating_sub(began.elapsed());
        let answer = match tokio::time::timeout(left, asked).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => return as_it_was(),
            Err(_) if hop == 0 => return Answer::No(504),
            // (Somebody further on is slow: MPV can wait for him itself.)
            Err(_) => return Answer::There(place.into()),
        };
        let status = answer.status();
        if status.is_success() {
            return Answer::There(place.into());
        }
        let next = answer
            .headers()
            .get(header::LOCATION)
            .filter(|_| status.is_redirection())
            .and_then(|to| place.join(to.to_str().ok()?).ok())
            .filter(|to| ["http", "https"].contains(&to.scheme()));
        match next {
            Some(next) => place = next,
            // (Further on it may only want a cookie, which MPV would have.)
            None if status.is_redirection() || (hop > 0 && matches!(status.as_u16(), 401 | 403)) => {
                return as_it_was();
            }
            None => return Answer::No(status.as_u16()),
        }
    }
    as_it_was()
}

async fn send_on(mut stream: TcpStream) -> std::io::Result<()> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let read = stream.read_buf(&mut head).await?;
        if read == 0 || head.len() > 16 * 1024 {
            return Ok(());
        }
    }
    let head = String::from_utf8_lossy(&head);
    let film = head
        .split(' ')
        .nth(1)
        .and_then(|path| path.strip_prefix('/')?.strip_prefix(STAND_IN)?.split('/').next())
        .and_then(|id| films().iter().find(|film| film.id == id).cloned());
    let part = head
        .lines()
        .find_map(|line| line.to_ascii_lowercase().strip_prefix("range:").map(|part| part.trim().to_owned()));
    let answer = match film {
        Some(film) => film.place(&part.unwrap_or_default()).await,
        None => Answer::No(404),
    };
    let first = match answer {
        Answer::There(place) => format!("302 Found\r\nLocation: {place}\r\nCache-Control: no-store"),
        Answer::No(status) => format!("{status} No"),
    };
    let all = format!("HTTP/1.1 {first}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(all.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// A server that gives these answers one after the other, and counts who came.
    async fn server(answers: &'static [&'static str]) -> (u16, Arc<AtomicUsize>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let came = Arc::new(AtomicUsize::new(0));
        let count = came.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    stream.read_buf(&mut head).await.unwrap();
                }
                let turn = count.fetch_add(1, Ordering::SeqCst).min(answers.len() - 1);
                let answer = answers[turn].replace("PORT", &port.to_string());
                let answer = format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (port, came)
    }

    #[tokio::test]
    async fn a_source_that_sends_on_is_asked_once() {
        let (port, came) = server(&[
            "302 Found\r\nLocation: /resolve/2?a=1",
            "307 Temporary Redirect\r\nLocation: http://127.0.0.1:PORT/film.mkv",
            "206 Partial Content",
        ])
        .await;
        let link = format!("http://127.0.0.1:{port}/resolve/1");
        let film = Film::new(&link);
        let there = Answer::There(format!("http://127.0.0.1:{port}/film.mkv"));
        assert_eq!(film.place("bytes=0-").await, there);
        // (Twice the same, but the link is new.)
        assert_eq!(film.place("bytes=0-").await, there);
        assert_eq!(film.place("bytes=9-").await, there);
        assert_eq!(came.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_films_link_that_ran_out_is_asked_for_again() {
        let (port, came) = server(&["302 Found\r\nLocation: /old", "200 OK", "302 Found\r\nLocation: /new", "200 OK"]).await;
        let film = Film::new(&format!("http://127.0.0.1:{port}/resolve/1"));
        let there = |name: &str| Answer::There(format!("http://127.0.0.1:{port}/{name}"));
        assert_eq!(film.place("bytes=0-").await, there("old"));
        let Some(long_ago) = Instant::now().checked_sub(FRESH * 2) else { return };
        film.found.lock().await.as_mut().unwrap().at = long_ago;
        // A jump, which finds nothing there and so comes again.
        assert_eq!(film.place("bytes=9-").await, there("old"));
        assert_eq!(film.place("bytes=9-").await, there("new"));
        assert_eq!(film.place("bytes=9-").await, there("new"));
        assert_eq!(came.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn a_no_is_passed_on_and_asked_again_the_next_time() {
        let (port, came) = server(&["429 Too Many Requests", "200 OK"]).await;
        let link = format!("http://127.0.0.1:{port}/film.mkv");
        let film = Film::new(&link);
        assert_eq!(film.place("").await, Answer::No(429));
        assert_eq!(film.place("").await, Answer::There(link));
        assert_eq!(came.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn what_isnt_clear_is_left_to_mpv() {
        // Sent on to where the answer is no: that may be for want of a cookie.
        let (port, _) = server(&["302 Found\r\nLocation: /film.mkv", "403 Forbidden"]).await;
        let link = format!("http://127.0.0.1:{port}/resolve/1");
        assert_eq!(ask(&link).await, Answer::There(link.clone()));
        // But a film that isn't there isn't there.
        let (port, _) = server(&["302 Found\r\nLocation: /film.mkv", "404 Not Found"]).await;
        assert_eq!(ask(&format!("http://127.0.0.1:{port}/resolve/1")).await, Answer::No(404));
        // Nobody there at all.
        assert_eq!(ask("http://127.0.0.1:9/a").await, Answer::There("http://127.0.0.1:9/a".into()));
    }

    #[tokio::test]
    async fn mpv_is_sent_on() {
        let (port, came) =
            server(&["302 Found\r\nLocation: http://127.0.0.1:PORT/film.mkv", "200 OK"]).await;
        let film = anew(&format!("http://127.0.0.1:{port}/resolve/1"));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(send_on(stream));
            }
        });
        let client = Client::builder().redirect(redirect::Policy::none()).no_proxy().build().unwrap();
        for _ in 0..3 {
            let answer =
                client.get(format!("http://{at}/{STAND_IN}{}/a.mkv", film.id)).send().await.unwrap();
            assert_eq!(answer.status(), 302);
            assert_eq!(
                answer.headers()[header::LOCATION],
                format!("http://127.0.0.1:{port}/film.mkv").as_str()
            );
        }
        assert_eq!(came.load(Ordering::SeqCst), 2);
        assert!(led_on(&film.link));
        let stranger = client.get(format!("http://{at}/{STAND_IN}1/a.mkv")).send().await.unwrap();
        assert_eq!(stranger.status(), 404);
    }
}
