//! Stands in for every outside service and remembers what it was asked.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use ib_core::Settings;
use ib_core::db::lock;
use percent_encoding::percent_decode_str;
use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Value,
}

pub struct Answer {
    pub status: u16,
    pub headers: String,
    pub body: String,
}

impl From<(u16, Value)> for Answer {
    fn from((status, body): (u16, Value)) -> Self {
        Self { status, headers: "Content-Type: application/json\r\n".into(), body: body.to_string() }
    }
}

pub struct Server {
    pub url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Server {
    pub fn new<A: Into<Answer>>(answer: impl Fn(&Asked) -> A + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (log, answer) = (asked.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let request = read(&stream);
                    lock(&log).push(request.clone());
                    write(&stream, answer(&request).into());
                });
            }
        });
        Self { url, asked }
    }

    /// Give these answers one after another, then repeat the last one.
    pub fn in_turn(answers: Vec<(u16, Value)>) -> Self {
        let next = Mutex::new(0);
        Self::new(move |_| {
            let mut next = lock(&next);
            *next += 1;
            answers[(*next - 1).min(answers.len() - 1)].clone()
        })
    }

    pub fn asked(&self) -> Vec<Asked> {
        lock(&self.asked).clone()
    }

    /// Settings that send every service here, with dummy keys. `more` wins.
    pub fn settings(&self, more: &[(&str, &str)]) -> Arc<Settings> {
        let mut values: Vec<(&str, &str)> = [
            "OPENAI_BASE_URL",
            "XAI_BASE_URL",
            "XAI_MANAGEMENT_BASE_URL",
            "TAVILY_BASE_URL",
            "FRED_BASE_URL",
            "POLYMARKET_GAMMA_BASE_URL",
            "POLYMARKET_DATA_BASE_URL",
        ]
        .map(|name| (name, self.url.as_str()))
        .to_vec();
        values.extend(
            ["OPENAI_API_KEY", "XAI_API_KEY", "TAVILY_API_KEY", "FRED_API_KEY"]
                .map(|name| (name, "dummy-key")),
        );
        values.extend(more);
        ib_core::testing::settings(&values)
    }
}

fn read(stream: &TcpStream) -> Asked {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let address = line.split(' ').nth(1).unwrap_or_default().to_string();
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim().split_once(": ") else { break };
        headers.insert(name.to_lowercase(), value.to_string());
    }
    let length = headers.get("content-length").map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let decode = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
    let (path, query) = address.split_once('?').unwrap_or((&address, ""));
    let query = query.split('&').filter_map(|pair| pair.split_once('='));
    Asked {
        path: path.to_string(),
        query: query.map(|(name, value)| (decode(name), decode(value))).collect(),
        headers,
        body: serde_json::from_slice(&body).unwrap_or_default(),
    }
}

fn write(mut stream: &TcpStream, answer: Answer) {
    let (status, headers, body) = (answer.status, answer.headers, answer.body);
    // The client may have stopped waiting, which some tests want.
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Status\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
