//! Web requests with the time limits and error names of the Python app's HTTP library.

use std::time::Duration;

use ib_core::settings::Secret;
use ib_core::{Error, Result};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use ureq::{Agent, RequestBuilder, Timeout};

const KEPT_IN_PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'_').remove(b'.').remove(b'-').remove(b'~');

/// A name from outside as one safe part of an address.
pub fn path_part(text: &str) -> String {
    utf8_percent_encode(text, KEPT_IN_PATH).to_string()
}

pub struct Http(Agent);

pub struct Reply {
    pub status: u16,
    pub content_type: String,
    pub text: String,
}

impl Http {
    /// `seconds` limits connecting and each wait for data, not the whole request.
    pub fn new(seconds: f64) -> Self {
        Self::build(seconds, |config| config.max_redirects(0))
    }

    /// For pages from search results: follows redirects, but stops after `total` seconds.
    pub fn for_pages(seconds: f64, total: f64, user_agent: &str) -> Self {
        let total = Duration::from_secs_f64(total);
        Self::build(seconds, |config| {
            config.max_redirects(20).timeout_global(Some(total)).user_agent(user_agent)
        })
    }

    fn build(seconds: f64, adjust: impl FnOnce(Builder) -> Builder) -> Self {
        // A setting too large for a duration means no limit.
        let wait = Duration::try_from_secs_f64(seconds).ok();
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects_will_error(false)
            // A new connection for each request. The server may have closed an old one, and a
            // paid question must not fail or repeat because of that.
            .max_idle_connections(0)
            .timeout_resolve(wait)
            .timeout_connect(wait)
            .timeout_per_read(wait)
            .timeout_per_write(wait);
        Self(adjust(config).build().new_agent())
    }

    pub fn get(&self, url: &str, query: &[(&str, String)], key: Option<&Secret>) -> Result<Reply> {
        let request = self.0.get(url).query_pairs(query.iter().map(|(name, value)| (*name, value)));
        read(with_key(request, key).call())
    }

    pub fn post(&self, url: &str, key: Option<&Secret>, body: &Value) -> Result<Reply> {
        read(with_key(self.0.post(url), key).send_json(body))
    }
}

type Builder = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;

fn with_key<B>(request: RequestBuilder<B>, key: Option<&Secret>) -> RequestBuilder<B> {
    match key {
        Some(key) => request.header("Authorization", format!("Bearer {}", key.expose())),
        None => request,
    }
}

/// Read at most 10 MB, which is the library's own limit.
fn read(response: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Reply> {
    let mut response = response.map_err(failure)?;
    let content_type = response.headers().get("content-type").and_then(|value| value.to_str().ok());
    Ok(Reply {
        status: response.status().as_u16(),
        content_type: content_type.unwrap_or_default().to_lowercase(),
        text: response.body_mut().read_to_string().map_err(failure)?,
    })
}

/// The ledger stores these names. The library's own text can hold the address, and an
/// address can hold a key, so it is not passed on.
fn failure(error: ureq::Error) -> Error {
    use std::io::ErrorKind;
    let class = match &error {
        ureq::Error::Timeout(Timeout::Connect | Timeout::Resolve) => "ConnectTimeout",
        ureq::Error::Timeout(Timeout::PerWrite) => "WriteTimeout",
        ureq::Error::Timeout(_) => "ReadTimeout",
        ureq::Error::Io(error) => match error.kind() {
            ErrorKind::UnexpectedEof => "RemoteProtocolError",
            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => "ReadError",
            ErrorKind::BrokenPipe => "WriteError",
            _ => "ConnectError",
        },
        ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_) => "ConnectError",
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => "UnsupportedProtocol",
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => "TooManyRedirects",
        ureq::Error::Decompress(..) => "DecodingError",
        _ => "RemoteProtocolError",
    };
    Error::provider(class, format!("The request failed ({class})."))
}

impl Reply {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn success(self) -> Result<Self> {
        if self.is_success() {
            return Ok(self);
        }
        Err(Error::provider("HTTPStatusError", format!("The service answered HTTP {}.", self.status)))
    }

    pub fn json(&self) -> Result<Value> {
        serde_json::from_str(&self.text)
            .map_err(|_| Error::provider("JSONDecodeError", "The service did not answer with JSON."))
    }
}
