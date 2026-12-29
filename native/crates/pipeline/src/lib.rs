//! One analysis from the typed question to the published forecast.

use std::sync::Arc;

use ib_core::ports::{MarketSource, ModelClient, PageReader, RetrievalLane, SearchClient};
use ib_core::{Database, Settings};

pub struct Processor {
    pub database: Arc<Database>,
    pub settings: Arc<Settings>,
    pub openai: Arc<dyn ModelClient>,
    pub xai: Arc<dyn ModelClient>,
    pub search: Arc<dyn SearchClient>,
    pub markets: Arc<dyn MarketSource>,
    pub lanes: Vec<Arc<dyn RetrievalLane>>,
    pub pages: Arc<dyn PageReader>,
    /// Off in tests: the run then uses saved markets and fixed rules only.
    pub enable_remote_calls: bool,
}

impl Processor {
    /// Run the whole analysis. A failure is saved on the request, never returned.
    pub fn process_request(&self, _request_id: i32) {
        todo!("pipeline")
    }
}
