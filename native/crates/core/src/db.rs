//! PostgreSQL connections. A `Session` behaves like the Python one: the first statement
//! opens a transaction, and only `commit` keeps the changes.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use postgres::config::Host;
use postgres::types::ToSql;
use postgres::{Client, Config, NoTls, Row};

use crate::{Error, Result};

/// The schema this version reads and writes. It is the last Alembic revision of the Python app.
pub const REVISION: &str = "a7b8c9d0e1f2";
const SCHEMA: &str = include_str!("schema.sql");

type Params<'a> = &'a [&'a (dyn ToSql + Sync)];

pub struct Database {
    config: Config,
    idle: Mutex<Vec<Client>>,
}

impl Database {
    /// Read the address only. The first session connects.
    pub fn new(url: &str) -> Result<Arc<Self>> {
        let url = url.replacen("postgresql+psycopg://", "postgresql://", 1);
        // The parser's message can repeat the address, which holds a password.
        let mut config: Config = url
            .parse()
            .map_err(|_| Error::Unavailable("DATABASE_URL is not a valid PostgreSQL address.".into()))?;
        config.connect_timeout(Duration::from_secs(5)).application_name("IntelliBot");
        config.options("-c timezone=UTC");
        Ok(Arc::new(Self { config, idle: Mutex::new(Vec::new()) }))
    }

    pub fn session(self: &Arc<Self>) -> Result<Session> {
        loop {
            // A connection that sat idle may have died with a database restart.
            let Some(mut client) = lock(&self.idle).pop() else { break };
            if client.is_valid(Duration::from_secs(5)).is_ok() {
                return Ok(Session { client: Some(client), open: false, database: self.clone() });
            }
        }
        let client = self.config.connect(NoTls).map_err(|error| match error.as_db_error() {
            Some(reason) if !reason.code().code().starts_with("57P") => {
                Error::Unavailable(format!("The database refused the connection: {}", reason.message()))
            }
            _ => Error::Unavailable("The database is not running.".into()),
        })?;
        Ok(Session { client: Some(client), open: false, database: self.clone() })
    }

    pub fn name(&self) -> &str {
        self.config.get_dbname().or(self.config.get_user()).unwrap_or_default()
    }

    /// One of PostgreSQL's own programs, set to use this database. The password goes through
    /// the environment, because every program can read another one's command line.
    pub fn tool(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command.env("PGDATABASE", self.name()).env("PGCONNECT_TIMEOUT", "5");
        // In `localhost/name?host=/tmp` the last host counts, as it does for these programs.
        if let Some(host) = self.config.get_hosts().last() {
            command.env(
                "PGHOST",
                match host {
                    Host::Tcp(name) => OsStr::new(name),
                    Host::Unix(folder) => folder.as_os_str(),
                },
            );
        }
        if let Some(port) = self.config.get_ports().last() {
            command.env("PGPORT", port.to_string());
        }
        if let Some(user) = self.config.get_user() {
            command.env("PGUSER", user);
        }
        if let Some(password) = self.config.get_password() {
            command.env("PGPASSWORD", OsStr::from_bytes(password));
        }
        command
    }

    /// Create the tables in an empty database. Refuse one that another version set up.
    pub fn prepare(self: &Arc<Self>) -> Result<()> {
        let mut s = self.session()?;
        let tables: i64 =
            s.query_one("SELECT count(*) FROM pg_tables WHERE schemaname = 'public'", &[])?.get(0);
        if tables == 0 {
            s.batch(SCHEMA)?;
            return s.commit();
        }
        let version = s
            .query("SELECT version_num FROM alembic_version", &[])
            .ok()
            .and_then(|rows| rows.first().map(|row| row.get::<_, String>(0)));
        match version.as_deref() {
            Some(REVISION) => Ok(()),
            found => Err(Error::Unavailable(format!(
                "This database has version {}, but IntelliBot needs {REVISION}.",
                found.unwrap_or("unknown")
            ))),
        }
    }
}

pub struct Session {
    client: Option<Client>,
    open: bool,
    database: Arc<Database>,
}

impl Session {
    fn client(&mut self) -> Result<&mut Client> {
        let open = std::mem::replace(&mut self.open, true);
        let client = self.client.as_mut().expect("a session keeps its connection until it is dropped");
        if !open {
            client.batch_execute("BEGIN")?;
        }
        Ok(client)
    }

    pub fn query(&mut self, sql: &str, params: Params) -> Result<Vec<Row>> {
        Ok(self.client()?.query(sql, params)?)
    }

    pub fn query_one(&mut self, sql: &str, params: Params) -> Result<Row> {
        Ok(self.client()?.query_one(sql, params)?)
    }

    pub fn execute(&mut self, sql: &str, params: Params) -> Result<u64> {
        Ok(self.client()?.execute(sql, params)?)
    }

    pub fn batch(&mut self, sql: &str) -> Result<()> {
        Ok(self.client()?.batch_execute(sql)?)
    }

    pub(crate) fn insert(&mut self, table: &str, columns: &[&str], values: Params) -> Result<i32> {
        let marks: Vec<_> = (1..=columns.len()).map(|n| format!("${n}")).collect();
        let sql = format!(
            "INSERT INTO {table} ({}) VALUES ({}) RETURNING id",
            columns.join(", "),
            marks.join(", ")
        );
        Ok(self.query_one(&sql, values)?.get(0))
    }

    pub(crate) fn update(
        &mut self,
        table: &str,
        id: i32,
        columns: &[&str],
        values: Params,
        touch: bool,
    ) -> Result<()> {
        let mut sets: Vec<_> =
            columns.iter().enumerate().map(|(n, column)| format!("{column} = ${}", n + 2)).collect();
        if touch {
            sets.push("updated_at = now()".into());
        }
        let mut params: Vec<&(dyn ToSql + Sync)> = vec![&id];
        params.extend(values);
        self.execute(&format!("UPDATE {table} SET {} WHERE id = $1", sets.join(", ")), &params)?;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<()> {
        self.finish("COMMIT")
    }

    pub fn rollback(&mut self) -> Result<()> {
        self.finish("ROLLBACK")
    }

    fn finish(&mut self, sql: &str) -> Result<()> {
        if std::mem::replace(&mut self.open, false)
            && let Some(client) = self.client.as_mut()
        {
            client.batch_execute(sql)?;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Unsaved changes are dropped, as in Python. A broken connection is not kept.
        if self.rollback().is_ok()
            && let Some(client) = self.client.take()
        {
            lock(&self.database.idle).push(client);
        }
    }
}

/// One session shared by the parallel workers of an analysis. Hold it for a short group of
/// statements, never while waiting for a provider.
pub struct Db(Mutex<Session>);

impl Db {
    pub fn new(session: Session) -> Self {
        Self(Mutex::new(session))
    }

    pub fn with<R>(&self, work: impl FnOnce(&mut Session) -> Result<R>) -> Result<R> {
        work(&mut lock(&self.0))
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
