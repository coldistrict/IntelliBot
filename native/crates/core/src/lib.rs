//! What every part of IntelliBot shares: database rows, settings, the run ledger,
//! the scoring numbers and the interfaces between the pipeline and the providers.

pub mod cache;
pub mod db;
pub mod deadline;
pub mod drafts;
pub mod enums;
pub mod error;
pub mod fields;
pub mod ledger;
pub mod matching;
pub mod parallel;
pub mod params;
pub mod ports;
pub mod progress;
pub mod py;
pub mod rows;
pub mod scoring;
pub mod settings;
pub mod social_trust;
#[cfg(feature = "testing")]
pub mod testing;
pub mod values;

pub use db::{Database, Db, Session};
pub use error::{Error, Result};
pub use settings::Settings;

/// Add a line to the app's log. Never pass a key, a prompt or a provider's reply.
pub fn log(message: impl std::fmt::Display) {
    eprintln!("{} {message}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
}
