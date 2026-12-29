//! Runs analyses on background threads, one per request, and picks up interrupted ones.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use ib_core::db::lock;
use ib_core::enums::RequestStatus;
use ib_core::rows::AnalysisRequest;
use ib_core::{Database, Error, Result, log, progress, py};

/// The work itself. Tests replace it.
pub type Work = Arc<dyn Fn(i32) + Send + Sync>;

pub struct Dispatcher {
    database: Arc<Database>,
    work: Work,
    active: Arc<Mutex<HashSet<i32>>>,
}

impl Dispatcher {
    pub fn new(database: Arc<Database>, work: Work) -> Self {
        Self { database, work, active: Arc::default() }
    }

    /// Claim a request before changing it, so two clicks cannot start it twice.
    pub fn reserve(&self, id: i32) -> bool {
        lock(&self.active).insert(id)
    }

    pub fn release(&self, id: i32) {
        lock(&self.active).remove(&id);
    }

    /// Start a reserved request.
    pub fn start(&self, id: i32) -> Result<()> {
        let (database, work, active) = (self.database.clone(), self.work.clone(), self.active.clone());
        let spawned = std::thread::Builder::new().name(format!("analysis-{id}")).spawn(move || {
            if catch_unwind(AssertUnwindSafe(|| work(id))).is_err() {
                log(format!("Request {id} stopped on an unexpected error."));
                if let Err(error) = mark_failed(&database, id) {
                    log(format!("Request {id} could not be marked as failed ({}).", error.class()));
                }
            }
            lock(&active).remove(&id);
        });
        spawned.map(drop).map_err(|_| {
            self.release(id);
            Error::Internal("The analysis could not start.".into())
        })
    }

    /// Queue every unfinished analysis that nothing here is running, oldest first, and run them.
    pub fn resume_unfinished(&self) -> Result<Vec<i32>> {
        let mut s = self.database.session()?;
        let unfinished = AnalysisRequest::select(
            &mut s,
            "WHERE status IN ('queued', 'running') ORDER BY created_at, id",
            &[],
        )?;
        let mut ids = Vec::new();
        let queue = || {
            for mut request in unfinished.into_iter().filter(|request| self.reserve(request.id)) {
                ids.push(request.id);
                reset_to_queue(&mut request);
                request.update(&mut s, RESET_COLUMNS)?;
            }
            s.commit()
        };
        if let Err(error) = queue() {
            ids.iter().for_each(|&id| self.release(id));
            return Err(error);
        }
        for &id in &ids {
            self.start(id)?;
        }
        Ok(ids)
    }
}

pub const RESET_COLUMNS: &[&str] =
    &["status", "current_stage", "error_message", "started_at", "completed_at", "progress_json"];

pub fn reset_to_queue(request: &mut AnalysisRequest) {
    request.status = RequestStatus::Queued;
    request.current_stage = Some("queued".into());
    request.error_message = None;
    request.started_at = None;
    request.completed_at = None;
    request.progress_json = progress::initial();
}

fn mark_failed(database: &Arc<Database>, id: i32) -> Result<()> {
    let mut s = database.session()?;
    let Some(mut request) = AnalysisRequest::find(&mut s, id)? else { return Ok(()) };
    let stage = request.current_stage.clone().filter(|key| progress::stage_by_key(key).is_some());
    let reason = "An internal error stopped the analysis. Check the backend and provider settings.";
    progress::failed(&mut request, stage.as_deref().unwrap_or("normalize"), reason);
    request.status = RequestStatus::Failed;
    request.error_message = Some(reason.into());
    request.completed_at = Some(py::now());
    request.update(&mut s, &["status", "error_message", "completed_at", "progress_json", "current_stage"])?;
    s.commit()
}
