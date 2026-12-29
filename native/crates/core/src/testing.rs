//! Disposable databases for tests. Needs the `testing` feature and a local PostgreSQL.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use chrono::{DateTime, Utc};
use postgres::{Client, NoTls};

use crate::{Database, Settings};

/// `INTELLIBOT_TEST_SERVER` can name another server. The role must be able to create databases.
fn server() -> String {
    std::env::var("INTELLIBOT_TEST_SERVER").unwrap_or_else(|_| {
        let user = std::env::var("USER").unwrap_or_else(|_| "postgres".into());
        format!("postgresql://{user}@localhost/postgres?host=/tmp&port=5433")
    })
}

fn url(name: &str) -> String {
    server().replacen("/postgres?", &format!("/{name}?"), 1)
}

pub struct TestDb {
    name: String,
    pub database: Arc<Database>,
}

impl TestDb {
    /// An empty database with the current tables. It is removed when this value is dropped.
    pub fn new() -> Self {
        let db = Self::without_tables();
        db.database.prepare().expect("the tables");
        db
    }

    pub fn without_tables() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ib_test_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let mut admin = Client::connect(&server(), NoTls).expect("a PostgreSQL server for tests");
        admin
            .batch_execute(&format!("CREATE DATABASE {name} TEMPLATE template0 STRATEGY file_copy"))
            .expect("a new test database");
        let database = Database::new(&url(&name)).expect("a valid address");
        Self { name, database }
    }

    pub fn url(&self) -> String {
        url(&self.name)
    }
}

impl Default for TestDb {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        if let Ok(mut admin) = Client::connect(&server(), NoTls) {
            let _ = admin.batch_execute(&format!("DROP DATABASE {} WITH (FORCE)", self.name));
        }
    }
}

/// Settings from these values only. The environment and `.env` cannot reach a test.
pub fn settings(values: &[(&str, &str)]) -> Arc<Settings> {
    let values: HashMap<_, _> = values.iter().copied().collect();
    Arc::new(Settings::from_source(|name| values.get(name).map(|value| value.to_string())))
}

thread_local!(static CLOCK: Cell<Option<DateTime<Utc>>> = const { Cell::new(None) });

/// From here on, `py::now` answers `time` in this test.
pub fn stop_clock(time: DateTime<Utc>) {
    CLOCK.set(Some(time));
}

pub(crate) fn stopped_clock() -> Option<DateTime<Utc>> {
    CLOCK.get()
}
