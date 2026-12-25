//! The database, lent out to one user at a time.
//!
//! A connection of the database library can do one thing at a time: a second use
//! is answered with an error, and can leave the connection broken from then on.
//! Thirty rows that ask the cache at once ran into that all the time. They went
//! to the internet for what was on the disk, now and then one of them never
//! came back (a row that loads for ever), and what had to be saved was not. So
//! a connection belongs to whoever has it until he gives it back: one that
//! writes, and a few that only read the cache.

use std::{
    ops::{Deref, DerefMut},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError, RwLock},
    time::Duration,
};

use stremio_core::runtime::EnvError;
use tokio::sync::{Semaphore, SemaphorePermit};

const READERS: u32 = 3;
/// How long the end of the program waits for who still has a connection.
const LAST_WAIT: Duration = Duration::from_secs(1);

static DB: OnceLock<RwLock<Option<turso::Database>>> = OnceLock::new();
static WRITER: Shelf = Shelf::new(1, 10_000);
static READER: Shelf = Shelf::new(READERS, 2_000);

/// Returned when a database is installed after core storage has already
/// initialized its database handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DatabaseAlreadyInstalled;

impl std::fmt::Display for DatabaseAlreadyInstalled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("core database is already installed")
    }
}

impl std::error::Error for DatabaseAlreadyInstalled {}

/// Shares the application's Turso database with the Stremio core storage
/// environment.
pub fn install_database(database: turso::Database) -> Result<(), DatabaseAlreadyInstalled> {
    DB.set(RwLock::new(Some(database)))
        .map_err(|_| DatabaseAlreadyInstalled)
}

/// Prevents new core-storage database work and releases its retained handles.
pub async fn shutdown_database() {
    WRITER.close().await;
    READER.close().await;
    if let Some(database) = DB.get() {
        database
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// The connection for everything that changes something. Never ask for it while
/// holding it: there is one.
pub(crate) async fn writer() -> Result<Lent, EnvError> {
    WRITER.lend().await
}

/// One of the few that only read.
pub(crate) async fn reader() -> Result<Lent, EnvError> {
    READER.lend().await
}

struct Shelf {
    places: u32,
    room: Semaphore,
    idle: Mutex<Vec<turso::Connection>>,
    cache_kib: u32,
}

impl Shelf {
    const fn new(places: u32, cache_kib: u32) -> Self {
        Self {
            places,
            room: Semaphore::const_new(places as usize),
            idle: Mutex::new(Vec::new()),
            cache_kib,
        }
    }

    async fn lend(&'static self) -> Result<Lent, EnvError> {
        let room = self.room.acquire().await.map_err(|_| not_there())?;
        let idle = self.idle().pop();
        let connection = match idle {
            Some(connection) => connection,
            None => open(self.cache_kib).await?,
        };
        Ok(Lent {
            connection: Some(connection),
            shelf: self,
            _room: room,
        })
    }

    async fn close(&self) {
        let everyone = tokio::time::timeout(LAST_WAIT, self.room.acquire_many(self.places)).await;
        if everyone.is_err() {
            tracing::warn!("a database connection was still in use at the end");
        }
        self.room.close();
        self.idle().clear();
    }

    fn idle(&self) -> MutexGuard<'_, Vec<turso::Connection>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A connection of your own, until it is dropped.
pub(crate) struct Lent {
    connection: Option<turso::Connection>,
    shelf: &'static Shelf,
    // (Goes after `drop` has put the connection back.)
    _room: SemaphorePermit<'static>,
}

impl Deref for Lent {
    type Target = turso::Connection;

    fn deref(&self) -> &turso::Connection {
        self.connection.as_ref().expect("lent until it is dropped")
    }
}

impl DerefMut for Lent {
    fn deref_mut(&mut self) -> &mut turso::Connection {
        self.connection.as_mut().expect("lent until it is dropped")
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // One that something went wrong with isn't lent out again.
        if let Some(connection) = self.connection.take()
            && !std::thread::panicking()
            && !self.shelf.room.is_closed()
        {
            self.shelf.idle().push(connection);
        }
    }
}

fn not_there() -> EnvError {
    EnvError::Other(
        "application database must be installed before core storage is used".to_owned(),
    )
}

async fn open(cache_kib: u32) -> Result<turso::Connection, EnvError> {
    let database = DB
        .get()
        .and_then(|slot| {
            slot.read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        })
        .ok_or_else(not_there)?;
    let connection = database
        .connect()
        .map_err(|error| EnvError::Other(error.to_string()))?;
    connection
        .execute_batch(&format!(
            "PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -{cache_kib};
             PRAGMA busy_timeout = 1000;"
        ))
        .await
        .map_err(|error| EnvError::Other(error.to_string()))?;
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (One test: the database is one for the whole program.)
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn many_at_once_all_get_their_answer() {
        let folder = std::env::temp_dir().join(format!("core-env-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("test.db");
        let database = turso::Builder::new_local(&file.to_string_lossy())
            .build()
            .await
            .unwrap();
        install_database(database).unwrap();
        writer()
            .await
            .unwrap()
            .execute("CREATE TABLE kept (name TEXT PRIMARY KEY, body BLOB)", ())
            .await
            .unwrap();

        let mut everyone = Vec::new();
        for who in 0..48_u32 {
            everyone.push(tokio::spawn(async move {
                for turn in 0..20_u32 {
                    let name = format!("{}", (who + turn) % 12);
                    if who % 4 == 0 {
                        writer()
                            .await
                            .unwrap()
                            .execute(
                                "INSERT INTO kept VALUES (?, ?)
                                 ON CONFLICT(name) DO UPDATE SET body = excluded.body",
                                (name, vec![7_u8; 30_000]),
                            )
                            .await
                            .unwrap();
                    } else {
                        let connection = reader().await.unwrap();
                        let mut rows = connection
                            .query("SELECT body FROM kept WHERE name = ?", [name])
                            .await
                            .unwrap();
                        if let Some(row) = rows.next().await.unwrap() {
                            assert_eq!(row.get::<Vec<u8>>(0).unwrap().len(), 30_000);
                        }
                    }
                }
            }));
        }
        for one in everyone {
            tokio::time::timeout(Duration::from_secs(30), one)
                .await
                .expect("nobody waits for ever")
                .expect("nobody fails");
        }

        shutdown_database().await;
        assert!(reader().await.is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}
