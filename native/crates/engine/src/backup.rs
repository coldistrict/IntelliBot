//! A daily copy of the research, made with PostgreSQL's own `pg_dump`.
//!
//! The name of a copy says which database it holds, when it was made and how many analyses
//! are in it: `polymarket_copilot 2026-12-29 110812 58 analyses.dump`. Nothing else has to be
//! remembered, so the files and the status on screen cannot disagree.

use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDateTime, TimeDelta, TimeZone, Utc};
use ib_core::db::lock;
use ib_core::params::Params;
use ib_core::values::ToJson;
use ib_core::{Database, Error, Result, log, py};
use serde_json::{Value, json};

/// Where Homebrew puts PostgreSQL's programs. An app opened from Finder has no useful PATH.
const TOOLS: [&str; 2] = ["/opt/homebrew/opt/postgresql@16/bin", "/usr/local/opt/postgresql@16/bin"];
const KEPT: usize = 14;
const TIME: &str = "%Y-%m-%d %H%M%S";
/// The folder made inside the second place.
const SECOND_NAME: &str = "IntelliBot Backups";

#[derive(Clone)]
struct Copy {
    path: PathBuf,
    made_at: DateTime<Utc>,
    analyses: i64,
}

impl Copy {
    fn read(path: PathBuf, database: &str) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let rest = name.strip_prefix(database)?.strip_prefix(' ')?.strip_suffix(" analyses.dump")?;
        let (time, analyses) = rest.rsplit_once(' ')?;
        let time = NaiveDateTime::parse_from_str(time, TIME).ok()?;
        let made_at = Local.from_local_datetime(&time).earliest()?.to_utc();
        let analyses = analyses.parse().ok()?;
        Some(Self { path, made_at, analyses })
    }
}

/// The copies of one database in a folder, the newest first.
fn copies(folder: &Path, database: &str) -> Vec<Copy> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = files.filter_map(|file| Copy::read(file.path(), database)).collect();
    found.sort_by_key(|copy| std::cmp::Reverse(copy.made_at));
    found
}

/// Keep the newest copies, and every copy that holds more analyses than the newest.
fn prune(folder: &Path, database: &str) {
    let copies = copies(folder, database);
    let Some(newest) = copies.first() else { return };
    for old in copies.iter().skip(KEPT).filter(|copy| copy.analyses <= newest.analyses) {
        if let Err(error) = fs::remove_file(&old.path) {
            log(format!("An old backup could not be removed: {error}"));
        }
    }
}

pub struct Backups {
    database: Arc<Database>,
    /// Backups are off without a folder, as in tests and tools.
    folder: Option<PathBuf>,
    second: Mutex<Option<PathBuf>>,
    /// What went wrong the last time, for the screen.
    problem: Mutex<Option<String>>,
    working: Mutex<()>,
}

impl Backups {
    pub fn new(database: Arc<Database>, folder: Option<&str>, second: Option<&str>) -> Self {
        Self {
            database,
            folder: folder.map(PathBuf::from),
            second: Mutex::new(second.map(PathBuf::from)),
            problem: Mutex::new(None),
            working: Mutex::new(()),
        }
    }

    /// Look now and then every hour whether a copy is due.
    pub fn start(self: &Arc<Self>) {
        if self.folder.is_none() {
            return;
        }
        let backups = Arc::downgrade(self);
        let work = move || {
            while let Some(backups) = backups.upgrade() {
                backups.run();
                drop(backups);
                std::thread::sleep(Duration::from_secs(3600));
            }
        };
        if std::thread::Builder::new().name("backups".into()).spawn(work).is_err() {
            log("The backups could not start.");
        }
    }

    pub fn call(&self, method: &str, p: &Params) -> Option<Result<Value>> {
        match method {
            "backup.status" => {}
            "backup.run" => self.run(),
            "backup.second_folder" => match p.text("folder", 4000) {
                Ok(folder) => {
                    *lock(&self.second) = folder.map(PathBuf::from);
                    self.run();
                }
                Err(error) => return Some(Err(error)),
            },
            _ => return None,
        }
        Some(Ok(self.status()))
    }

    fn status(&self) -> Value {
        let database = self.database.name();
        let place = |folder: Option<PathBuf>| {
            let copies = folder.as_deref().map(|folder| copies(folder, database)).unwrap_or_default();
            json!({
                "folder": folder,
                "copies": copies.len(),
                "last_at": copies.first().map(|copy| copy.made_at.to_json()),
                "last_analyses": copies.first().map(|copy| copy.analyses),
            })
        };
        let second = lock(&self.second).clone();
        json!({
            "main": place(self.folder.clone()),
            "second": second.map(|folder| place(Some(folder.join(SECOND_NAME)))),
            "problem": *lock(&self.problem),
        })
    }

    /// Make a copy if the newest is a day old, and bring the second place up to date.
    fn run(&self) {
        let Some(folder) = &self.folder else { return };
        let _working = lock(&self.working);
        let result = self.copy_if_due(folder).and_then(|()| self.copy_to_second(folder));
        let problem = result.err().map(|error| match error {
            Error::Internal(text) | Error::Unavailable(text) => text,
            error => format!("The backup failed ({}).", error.class()),
        });
        if let Some(problem) = &problem {
            log(format!("Backup: {problem}"));
        }
        *lock(&self.problem) = problem;
    }

    fn copy_if_due(&self, folder: &Path) -> Result<()> {
        let database = self.database.name();
        let newest = copies(folder, database).into_iter().next();
        let analyses: i64 =
            self.database.session()?.query_one("SELECT count(*) FROM analysis_requests", &[])?.get(0);
        if analyses == 0 {
            // An empty database is normal on the first day and alarming later.
            return newest.map_or(Ok(()), |copy| {
                Err(Error::Internal(format!(
                    "The database is empty, but the last backup holds {} analyses. \
                     No new backup is made, and the old ones stay.",
                    copy.analyses
                )))
            });
        }
        if newest.is_some_and(|copy| (py::now() - copy.made_at).abs() < TimeDelta::days(1)) {
            return Ok(());
        }
        make_folder(folder)?;
        let tools =
            TOOLS.iter().map(Path::new).find(|tools| tools.join("pg_dump").exists()).ok_or_else(|| {
                Error::Internal("PostgreSQL's pg_dump was not found, so no backup was made.".into())
            })?;
        let unfinished = folder.join(format!("{database}.unfinished"));
        let mut dump = self.database.tool(&tools.join("pg_dump"));
        finish(dump.args(["--format=custom", "--no-password", "--file"]).arg(&unfinished))?;
        // Read the whole copy back. A damaged one must not push out a good one.
        finish(Command::new(tools.join("pg_restore")).arg("--file=/dev/null").arg(&unfinished))?;
        let time = Local::now().format(TIME);
        keep(&unfinished, &folder.join(format!("{database} {time} {analyses} analyses.dump")))?;
        log(format!("Saved a backup with {analyses} analyses."));
        prune(folder, database);
        Ok(())
    }

    fn copy_to_second(&self, folder: &Path) -> Result<()> {
        let Some(second) = lock(&self.second).clone() else { return Ok(()) };
        let database = self.database.name();
        let Some(newest) = copies(folder, database).into_iter().next() else { return Ok(()) };
        // Never make the place itself: it can be a disk that is not connected now.
        if !second.is_dir() {
            return Err(Error::Internal(format!(
                "The second backup folder is not available: {}",
                second.display()
            )));
        }
        let second = second.join(SECOND_NAME);
        make_folder(&second)?;
        let target = second.join(newest.path.file_name().unwrap_or_default());
        if !target.exists() {
            let unfinished = second.join(format!("{database}.unfinished"));
            fs::copy(&newest.path, &unfinished).map_err(|error| failed(&error.to_string()))?;
            keep(&unfinished, &target)?;
            prune(&second, database);
        }
        Ok(())
    }
}

fn failed(reason: &str) -> Error {
    Error::Internal(format!("The backup failed: {}", reason.trim()))
}

fn make_folder(folder: &Path) -> Result<()> {
    let made = fs::DirBuilder::new().recursive(true).mode(0o700).create(folder);
    made.map_err(|error| failed(&error.to_string()))
}

/// Give a complete copy its name. A file with a final name is always whole.
fn keep(unfinished: &Path, target: &Path) -> Result<()> {
    let work = || {
        fs::set_permissions(unfinished, fs::Permissions::from_mode(0o600))?;
        fs::File::open(unfinished)?.sync_all()?;
        fs::rename(unfinished, target)
    };
    work().map_err(|error| failed(&error.to_string()))
}

fn finish(command: &mut Command) -> Result<()> {
    let output = command.output().map_err(|error| failed(&error.to_string()))?;
    if output.status.success() { Ok(()) } else { Err(failed(&String::from_utf8_lossy(&output.stderr))) }
}
