//! What the add-ons said the last time. With it Home is there at once, and without the internet too.

use crate::{app::later, env};
use futures::future::BoxFuture;
use std::{
    collections::{HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, SystemTime},
};
use stremio_core::runtime::EnvError;

pub type Answer = Result<Arc<Vec<u8>>, EnvError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A row of titles: shown at once as it was, and asked for anew behind it.
    Row,
    /// All about a title: asked for anew, and as it was only if no answer comes.
    About,
    /// Whether new episodes are out. The core asks for it every six hours, whether an answer came or not: so there has to be one.
    News,
}

/// So long nobody asks again.
const ROW_IS_NEW: Duration = Duration::from_secs(90);
const ABOUT_IS_NEW: Duration = Duration::from_secs(60 * 60);
/// A row older than this isn't shown before the new one, only without the internet.
const ROW_IS_OLD: Duration = Duration::from_secs(10 * 24 * 60 * 60);
/// How long an answer may take while there is an older one.
const PATIENCE: Duration = Duration::from_millis(2500);
/// Larger ones aren't kept.
const LARGE: usize = 6 << 20;

/// Which are worth keeping: not what depends on the moment (channels), or on a word that somebody typed.
pub fn kind(link: &str) -> Option<Kind> {
    if link.ends_with("/feed.json") {
        return Some(Kind::About);
    }
    let (what, rest) = ["/catalog/", "/meta/"].iter().filter_map(|what| link.rfind(what).map(|at| (at, *what))).max().map(|(at, what)| (what, &link[at + what.len()..]))?;
    let about = rest.split('/').next()?;
    if crate::play::is_live(about) || rest.contains('?') || !rest.ends_with(".json") {
        return None;
    }
    match (what, rest) {
        ("/meta/", _) => Some(Kind::About),
        (_, rest) if rest.contains("/lastVideosIds=") => Some(Kind::News),
        (_, rest) if ["search=", "calendarVideosIds="].iter().any(|word| rest.contains(word)) => None,
        _ => Some(Kind::Row),
    }
}

/// One of Home's own: nothing is asked for but the row.
fn at_home(link: &str) -> bool {
    link.rfind("/catalog/").is_some_and(|at| link[at + 9..].split('/').count() == 2)
}

fn file(link: &str) -> PathBuf {
    let mut hash = DefaultHasher::new();
    link.hash(&mut hash);
    folder().join(format!("{:016x}", hash.finish()))
}

pub fn folder() -> PathBuf {
    env::home().join("answers")
}

/// What was said, and how long ago. (A box without power forgets what time it is: then it is very long ago.)
fn kept(link: &str) -> Option<(Duration, Arc<Vec<u8>>)> {
    let file = file(link);
    let when = file.metadata().ok()?.modified().ok()?;
    let bytes = std::fs::read(file).ok().filter(|bytes| !bytes.is_empty())?;
    Some((SystemTime::now().duration_since(when).unwrap_or(Duration::MAX), Arc::new(bytes)))
}

fn keep(link: &str, bytes: &[u8], before: Option<&[u8]>) {
    if bytes.len() > LARGE {
        return;
    }
    let file = file(link);
    let done = if before == Some(bytes) {
        std::fs::File::options().write(true).open(file).and_then(|file| file.set_modified(SystemTime::now()))
    } else {
        std::fs::create_dir_all(folder()).and_then(|()| env::write_whole(&file, bytes))
    };
    if let Err(error) = done {
        tracing::warn!(%error, "an answer couldn't be kept");
    }
}

/// `ask` goes to the internet, and `good` says whether an answer is one.
pub async fn get(link: String, kind: Kind, ask: impl Fn() -> BoxFuture<'static, Answer> + Send + 'static, good: fn(&[u8]) -> bool) -> Answer {
    if kind == Kind::News {
        return stubborn(ask, good).await;
    }
    let old = kept(&link).filter(|(_, bytes)| good(bytes));
    let new = if kind == Kind::Row { ROW_IS_NEW } else { ABOUT_IS_NEW };
    match old {
        Some((age, bytes)) if age < new => Ok(bytes),
        Some((age, bytes)) if kind == Kind::Row && age < ROW_IS_OLD => {
            env::spawn(anew(link, kind, ask, good, Some(bytes.clone()), None));
            Ok(bytes)
        }
        Some((_, bytes)) => {
            let (done, answer) = tokio::sync::oneshot::channel();
            env::spawn(anew(link, kind, ask, good, Some(bytes.clone()), Some(done)));
            match tokio::time::timeout(PATIENCE, answer).await {
                Ok(Ok(Ok(new))) => Ok(new),
                _ => Ok(bytes),
            }
        }
        None => {
            let answer = tried(kind, ask, good).await;
            if let Ok(bytes) = &answer
                && good(bytes)
            {
                keep(&link, bytes, None);
            }
            answer
        }
    }
}

type Done = tokio::sync::oneshot::Sender<Answer>;

/// Asks again for what is known, one at a time, and says so if it is something else now.
async fn anew(link: String, kind: Kind, ask: impl Fn() -> BoxFuture<'static, Answer> + Send + 'static, good: fn(&[u8]) -> bool, old: Option<Arc<Vec<u8>>>, done: Option<Done>) {
    static ASKED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
    let asked = || ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if done.is_none() && !asked().insert(link.clone()) {
        return;
    }
    let answer = tried(kind, ask, good).await.and_then(|bytes| if good(&bytes) { Ok(bytes) } else { Err(EnvError::Other("not an answer".to_owned())) });
    asked().remove(&link);
    if let Ok(bytes) = &answer {
        let before = old.as_ref().map(|old| old.as_slice());
        keep(&link, bytes, before);
        if done.is_none() && before != Some(bytes.as_slice()) && at_home(&link) {
            later(|tv| tv.rows_are_new());
        }
    }
    if let Some(done) = done {
        let _ = done.send(answer);
    }
}

/// A row is asked for a second and a third time: many add-ons are only busy for a moment.
async fn tried(kind: Kind, ask: impl Fn() -> BoxFuture<'static, Answer> + Send, good: fn(&[u8]) -> bool) -> Answer {
    for wait in if kind == Kind::Row { &[400, 1500][..] } else { &[] } {
        let answer = ask().await;
        if answer.as_ref().is_ok_and(|bytes| good(bytes)) {
            return answer;
        }
        tokio::time::sleep(Duration::from_millis(*wait)).await;
    }
    ask().await
}

/// Until there is an answer, for a quarter of an hour. Nobody waits for this one.
async fn stubborn(ask: impl Fn() -> BoxFuture<'static, Answer> + Send + 'static, good: fn(&[u8]) -> bool) -> Answer {
    for wait in [1, 2, 4, 8, 15, 30, 60, 120, 240, 420] {
        let answer = ask().await;
        if answer.as_ref().is_ok_and(|bytes| good(bytes)) {
            return answer;
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
    ask().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[test]
    fn what_is_worth_keeping() {
        assert_eq!(kind("https://v3-cinemeta.strem.io/catalog/movie/top.json"), Some(Kind::Row));
        assert_eq!(kind("https://v3-cinemeta.strem.io/catalog/movie/top/genre=Action.json"), Some(Kind::Row));
        assert_eq!(kind("https://an.add-on/meta/key/catalog/movie/top.json"), Some(Kind::Row));
        assert_eq!(kind("https://an.add-on/catalog/key/meta/series/tt1.json"), Some(Kind::About));
        assert_eq!(kind("https://cinemeta-catalogs.strem.io/feed.json"), Some(Kind::About));
        assert_eq!(kind("https://v3-cinemeta.strem.io/catalog/series/last-videos/lastVideosIds=tt1%2Ctt2.json"), Some(Kind::News));
        for link in ["catalog/movie/top/search=fox.json", "catalog/series/calendar-videos/calendarVideosIds=tt1.json", "catalog/tv/channels.json", "meta/tv/one.json", "stream/movie/tt1.json", "manifest.json", "catalog/movie"] {
            assert_eq!(kind(&format!("https://an.add-on/{link}")), None, "{link}");
        }
        assert!(at_home("https://an.add-on/catalog/movie/top.json"));
        assert!(!at_home("https://an.add-on/catalog/movie/top/genre=Action.json"));
    }

    fn whole(bytes: &[u8]) -> bool {
        bytes.starts_with(b"{")
    }

    /// An add-on that says these one after the other, and the last one from then on. `None`: no answer.
    fn says(words: &'static [Option<&'static str>]) -> (Arc<AtomicUsize>, impl Fn() -> BoxFuture<'static, Answer> + Send + 'static) {
        let count = Arc::new(AtomicUsize::new(0));
        let asked = count.clone();
        (count, move || {
            let word = words[asked.fetch_add(1, SeqCst).min(words.len() - 1)];
            async move { word.map(|word| Arc::new(word.as_bytes().to_vec())).ok_or_else(|| EnvError::Fetch("nobody there".to_owned())) }.boxed()
        })
    }

    fn text(answer: Answer) -> String {
        answer.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_else(|_| "none".to_owned())
    }

    fn put(link: &str, words: &str, age: Duration) {
        keep(link, words.as_bytes(), None);
        std::fs::File::options().write(true).open(file(link)).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }

    #[tokio::test]
    async fn a_row_is_there_at_once_and_new_the_next_time() {
        env::install_for_tests();
        let link = "https://an.add-on/catalog/movie/one.json";
        let (_, ask) = says(&[Some("{1}")]);
        assert_eq!(text(get(link.into(), Kind::Row, ask, whole).await), "{1}");
        // Just asked: not again.
        let (count, ask) = says(&[Some("{2}")]);
        assert_eq!((text(get(link.into(), Kind::Row, ask, whole).await), count.load(SeqCst)), ("{1}".into(), 0));
        // A while later: what was, at once, and what is, the next time.
        put(link, "{1}", Duration::from_secs(4000));
        let (count, ask) = says(&[Some("{2}")]);
        assert_eq!(text(get(link.into(), Kind::Row, ask, whole).await), "{1}");
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            if kept(link).unwrap().1.as_slice() == b"{2}" {
                break;
            }
        }
        assert_eq!(count.load(SeqCst), 1);
        assert_eq!(kept(link).unwrap().1.as_slice(), b"{2}");
        assert!(kept(link).unwrap().0 < Duration::from_secs(60));
    }

    #[tokio::test]
    async fn an_add_on_that_is_busy_for_a_moment() {
        env::install_for_tests();
        let (count, ask) = says(&[None, Some("too many requests"), Some("{1}")]);
        assert_eq!((text(get("https://an.add-on/catalog/movie/busy.json".into(), Kind::Row, ask, whole).await), count.load(SeqCst)), ("{1}".into(), 3));
    }

    #[tokio::test]
    async fn without_the_internet_a_title_is_what_it_was() {
        env::install_for_tests();
        let link = "https://an.add-on/meta/series/tt1.json";
        put(link, "{old}", Duration::from_secs(50 * 24 * 60 * 60));
        let (_, ask) = says(&[None]);
        assert_eq!(text(get(link.into(), Kind::About, ask, whole).await), "{old}");
        let (_, ask) = says(&[Some("{new}")]);
        assert_eq!(text(get(link.into(), Kind::About, ask, whole).await), "{new}");
        // Never seen, and nobody there.
        let (_, ask) = says(&[None]);
        assert_eq!(text(get("https://an.add-on/meta/series/tt2.json".into(), Kind::About, ask, whole).await), "none");
        // (Something that isn't an answer doesn't take the place of one.)
        put(link, "{old}", Duration::from_secs(50_000));
        let (_, ask) = says(&[Some("<html>")]);
        assert_eq!(text(get(link.into(), Kind::About, ask, whole).await), "{old}");
        assert_eq!(kept(link).unwrap().1.as_slice(), b"{old}");
    }

    #[tokio::test]
    async fn one_that_is_kept_and_broken_is_asked_for_again() {
        env::install_for_tests();
        let link = "https://an.add-on/catalog/movie/broken.json";
        put(link, "half of it", Duration::from_secs(5));
        let (_, ask) = says(&[Some("{1}")]);
        assert_eq!(text(get(link.into(), Kind::Row, ask, whole).await), "{1}");
    }
}
