use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// A request the user can correct. `status` uses the HTTP numbers of the Python API.
    Api {
        status: u16,
        detail: String,
    },
    /// PostgreSQL cannot be reached, or holds a schema this version does not know.
    Unavailable(String),
    Database(postgres::Error),
    /// The chosen market cannot be analyzed. The text is shown to the user.
    MarketSelection(String),
    /// The public market feed could not be read. An empty result is a separate case.
    MarketFeed(String),
    /// A run reached its limit on calls, tokens, cost or time.
    Budget(String),
    /// A provider call failed. `class` is the name the ledger stores.
    Provider {
        class: &'static str,
        message: String,
    },
    Internal(String),
}

impl Error {
    pub fn api(status: u16, detail: impl Into<String>) -> Self {
        Self::Api { status, detail: detail.into() }
    }

    pub fn provider(class: &'static str, message: impl Into<String>) -> Self {
        Self::Provider { class, message: message.into() }
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::provider("RuntimeError", message)
    }

    /// The ledger already holds rows with these Python class names, so new rows use them too.
    pub fn class(&self) -> &'static str {
        match self {
            Self::Api { .. } => "HTTPException",
            Self::Unavailable(_) => "OperationalError",
            Self::Database(_) => "DatabaseError",
            Self::MarketSelection(_) => "MarketSelectionError",
            Self::MarketFeed(_) => "MarketFeedUnavailable",
            Self::Budget(_) => "RunBudgetExceeded",
            Self::Provider { class, .. } => class,
            Self::Internal(_) => "RuntimeError",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "{error}"),
            Self::Api { detail: text, .. }
            | Self::Provider { message: text, .. }
            | Self::Unavailable(text)
            | Self::MarketSelection(text)
            | Self::MarketFeed(text)
            | Self::Budget(text)
            | Self::Internal(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Error {}

impl From<postgres::Error> for Error {
    fn from(error: postgres::Error) -> Self {
        if error.is_closed() || error.code().is_some_and(|c| c.code().starts_with("57P")) {
            return Self::Unavailable("The database is not running.".into());
        }
        Self::Database(error)
    }
}
