//! The whole app without its screens. The Mac app calls `ffi`, tests and tools call `Engine`.
//!
//! A screen sends a method name and JSON, such as `analyses.get` and `{"id": 47}`. The
//! answers have the same shape as the Python API had, which is how both are compared.

mod analyses;
mod audit;
mod backup;
pub mod dispatch;
mod ffi;
mod report;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use ib_core::db::{Session, lock};
use ib_core::params::Params;
use ib_core::{Database, Error, Result, Settings, log};
use ib_pipeline::Processor;
use ib_providers::{Api, Providers};
use serde_json::Value;

use analyses::Analyses;
use backup::Backups;
use dispatch::{Dispatcher, Work};

/// A tool that only reads never becomes the owner.
enum Owner {
    None,
    Holds(Box<Session>),
    Lost,
}

pub struct Engine {
    settings: Arc<Settings>,
    database: Arc<Database>,
    /// Holds the lock that keeps a second IntelliBot away from the same database.
    owner: Mutex<Owner>,
    analyses: Analyses,
    api: Arc<Api>,
    backups: Arc<Backups>,
}

impl Engine {
    /// Connect only. Nothing is written until `start`.
    pub fn open(settings: Settings) -> Result<Self> {
        let settings = Arc::new(settings);
        if settings.database_url.is_empty() {
            return Err(Error::Unavailable("No database is set for IntelliBot.".into()));
        }
        let database = Database::new(&settings.database_url)?;
        database.prepare()?;
        let (work_settings, work_database) = (settings.clone(), database.clone());
        let work: Work = Arc::new(move |id| {
            let providers = Providers::new(&work_settings, true);
            Processor {
                database: work_database.clone(),
                settings: work_settings.clone(),
                openai: providers.openai,
                xai: providers.xai,
                search: providers.search,
                markets: providers.markets,
                lanes: providers.lanes,
                pages: providers.pages,
                enable_remote_calls: true,
            }
            .process_request(id);
        });
        let analyses =
            Analyses { dispatcher: Dispatcher::new(database.clone(), work), database: database.clone() };
        let api = Arc::new(Api::new(settings.clone(), database.clone()));
        let folders = (settings.backup_folder.as_deref(), settings.second_backup_folder.as_deref());
        let backups = Arc::new(Backups::new(database.clone(), folders.0, folders.1));
        Ok(Self { settings, database, owner: Mutex::new(Owner::None), analyses, api, backups })
    }

    /// Continue interrupted analyses, and begin the outcome checks and the backups.
    pub fn start(&self) -> Result<()> {
        self.own(&mut lock(&self.owner))?;
        if self.settings.outcome_refresh_enabled {
            self.api.start_outcome_refresh();
        }
        self.backups.start();
        Ok(())
    }

    /// The lock ends with its connection, and so does every running analysis. Take the lock
    /// back once the database answers, then continue those analyses.
    fn keep_owning(&self) -> Result<()> {
        let mut owner = lock(&self.owner);
        if let Owner::Holds(s) = &mut *owner
            && s.query("SELECT 1", &[]).and_then(|_| s.commit()).is_err()
        {
            log("The connection to the database was lost.");
            *owner = Owner::Lost;
        }
        if matches!(*owner, Owner::Lost) {
            self.own(&mut owner)?;
            log("The database answers again.");
        }
        Ok(())
    }

    fn own(&self, owner: &mut Owner) -> Result<()> {
        let (s, is_alone) = self.claim()?;
        *owner = Owner::Holds(s.into());
        if is_alone {
            let resumed = self.analyses.dispatcher.resume_unfinished()?;
            if !resumed.is_empty() {
                log(format!("Restarted {} unfinished analysis request(s).", resumed.len()));
            }
        } else {
            log("Another program uses this database, so unfinished analyses were left alone.");
        }
        Ok(())
    }

    /// Refuse to run twice on one database. The answer is false when a program that sets no
    /// name is connected: the Python app does that, and it may be paying for the same analyses.
    fn claim(&self) -> Result<(Session, bool)> {
        let mut s = self.database.session()?;
        let row = s.query_one(
            "SELECT pg_try_advisory_lock(hashtext('IntelliBot')), NOT EXISTS (
                 SELECT FROM pg_stat_activity
                 WHERE datname = current_database() AND backend_type = 'client backend'
                   AND application_name = '')",
            &[],
        )?;
        s.commit()?;
        if !row.get::<_, bool>(0) {
            return Err(Error::Unavailable("IntelliBot is already open.".into()));
        }
        Ok((s, row.get(1)))
    }

    pub fn call(&self, method: &str, params: &Value) -> Result<Value> {
        // The app asks this every few seconds.
        if method == "analyses.active_count" {
            self.keep_owning()?;
        }
        self.analyses
            .call(method, &Params(params))
            .or_else(|| self.backups.call(method, &Params(params)))
            .or_else(|| self.api.call(method, params))
            .unwrap_or_else(|| Err(Error::api(404, format!("Unknown method {method}."))))
    }
}
