//! What Stremio's core needs from the machine: the internet, and a place to keep things.

use chrono::{DateTime, Utc};
use futures::{Future, FutureExt, future};
use http::Request;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{OnceLock, mpsc},
    time::Duration,
};
use stremio_core::{
    models::{ctx::Ctx, streaming_server::StreamingServer},
    runtime::{Env, EnvError, EnvFuture, TryEnvFuture},
};
use tokio::runtime::Handle;

static HOME: OnceLock<PathBuf> = OnceLock::new();
static RUNTIME: OnceLock<Handle> = OnceLock::new();
static ONE_BY_ONE: OnceLock<mpsc::Sender<future::BoxFuture<'static, ()>>> = OnceLock::new();
static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Where everything is kept, and what runs the work.
pub fn install(home: PathBuf, runtime: Handle) {
    let _ = std::fs::create_dir_all(home.join("core"));
    let _ = std::fs::create_dir_all(home.join("pictures"));
    let _ = HOME.set(home);
    let _ = RUNTIME.set(runtime.clone());
    let (sender, receiver) = mpsc::channel::<future::BoxFuture<'static, ()>>();
    let _ = ONE_BY_ONE.set(sender);
    std::thread::spawn(move || {
        for work in receiver {
            runtime.block_on(work);
        }
    });
}

pub fn home() -> &'static PathBuf {
    HOME.get().expect("installed first")
}

pub fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    RUNTIME.get().expect("installed first").spawn(work);
}

pub fn client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 (KHTML, like Gecko) Stremio/4.4.168 Chrome/110.0.0.0 Safari/537.36")
            // (Some add-ons sleep when nobody asks them, and need a while to wake up.)
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("the settings above are fine")
    })
}

/// A link without what could hold a key.
pub fn hidden(link: &str) -> String {
    url::Url::parse(link)
        .map(|link| format!("{}/…", link.origin().ascii_serialization()))
        .unwrap_or_default()
}

fn file(key: &str) -> PathBuf {
    home().join("core").join(format!("{key}.json"))
}

/// Written beside it first: a television loses its power at any time.
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let beside = path.with_extension("new");
    std::fs::write(&beside, bytes)?;
    std::fs::rename(beside, path)
}

pub enum TvEnv {}

impl Env for TvEnv {
    fn fetch<IN, OUT>(request: Request<IN>) -> TryEnvFuture<OUT>
    where
        IN: Serialize + Send + 'static,
        OUT: for<'de> Deserialize<'de> + Send + 'static,
    {
        let (parts, body) = request.into_parts();
        let body = (parts.method != http::Method::GET).then(|| serde_json::to_vec(&body));
        async move {
            let link = parts.uri.to_string();
            let mut ask = client()
                .request(parts.method, &link)
                .header("Origin", "https://app.strem.io")
                .header("Referer", "https://app.strem.io/");
            for (name, value) in &parts.headers {
                ask = ask.header(name, value);
            }
            if let Some(body) = body {
                ask = ask
                    .header("Content-Type", "application/json")
                    .body(body.map_err(|error| EnvError::Serde(error.to_string()))?);
            }
            let failed = |error: reqwest::Error| {
                let error = error.without_url();
                tracing::warn!(from = hidden(&link), %error, "no answer");
                EnvError::Fetch(error.to_string())
            };
            let answer = ask.send().await.map_err(failed)?;
            let status = answer.status();
            let bytes = answer.bytes().await.map_err(failed)?;
            serde_json::from_slice(&bytes).map_err(|error| {
                tracing::warn!(from = hidden(&link), %status, "an answer that says nothing");
                EnvError::Serde(error.to_string())
            })
        }
        .boxed()
    }

    fn get_storage<T: for<'de> Deserialize<'de> + Send + 'static>(key: &str) -> TryEnvFuture<Option<T>> {
        let read = match std::fs::read(file(key)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| EnvError::StorageReadError(error.to_string())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(EnvError::StorageReadError(error.to_string())),
        };
        future::ready(read).boxed()
    }

    fn set_storage<T: Serialize>(key: &str, value: Option<&T>) -> TryEnvFuture<()> {
        let done = match value {
            Some(value) => serde_json::to_vec(value)
                .map_err(|error| EnvError::Serde(error.to_string()))
                .and_then(|bytes| {
                    write_whole(&file(key), &bytes)
                        .map_err(|error| EnvError::StorageWriteError(error.to_string()))
                }),
            None => {
                let _ = std::fs::remove_file(file(key));
                Ok(())
            }
        };
        future::ready(done).boxed()
    }

    fn exec_concurrent<F: Future<Output = ()> + Send + 'static>(future: F) {
        spawn(future);
    }

    fn exec_sequential<F: Future<Output = ()> + Send + 'static>(future: F) {
        let _ = ONE_BY_ONE.get().expect("installed first").send(future.boxed());
    }

    fn now() -> DateTime<Utc> {
        Utc::now()
    }

    fn flush_analytics() -> EnvFuture<'static, ()> {
        future::ready(()).boxed()
    }

    fn analytics_context(_: &Ctx, _: &StreamingServer, _: &str) -> serde_json::Value {
        serde_json::Value::Null
    }

    #[cfg(debug_assertions)]
    fn log(message: String) {
        tracing::debug!("{message}");
    }
}
