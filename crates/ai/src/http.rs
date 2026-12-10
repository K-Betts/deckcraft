//! A minimal blocking HTTP client (ureq), and a fake for tests. Requests run on the agent's
//! worker thread, never the window's.

use std::time::Duration;

#[derive(Clone, Default)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Never prints header values: they carry API keys.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("Request").field("method", &self.method).field("url", &self.url).field("headers", &names).finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NetError {
    /// Nothing listens at the address (a local server that isn't started).
    Refused,
    Other(String),
}

pub trait Http: Send + Sync {
    fn send(&self, req: &Request) -> Result<Response, NetError>;
}

const MAX_BODY: u64 = 32 * 1024 * 1024;

pub struct Ureq {
    agent: ureq::Agent,
}

impl Default for Ureq {
    fn default() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // Local models on a laptop can take minutes for a long answer.
            .timeout_global(Some(Duration::from_secs(300)))
            .timeout_connect(Some(Duration::from_secs(10)))
            .user_agent("DeckCraft")
            .build()
            .into();
        Ureq { agent }
    }
}

fn refused(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::Io(io) => io.kind() == std::io::ErrorKind::ConnectionRefused,
        ureq::Error::ConnectionFailed => true,
        other => other.to_string().to_lowercase().contains("refused"),
    }
}

impl Http for Ureq {
    fn send(&self, req: &Request) -> Result<Response, NetError> {
        let fail = |e: ureq::Error| if refused(&e) { NetError::Refused } else { NetError::Other(e.to_string()) };
        let mut res = if req.method == "GET" {
            let mut b = self.agent.get(&req.url);
            for (k, v) in &req.headers {
                b = b.header(k, v);
            }
            b.call().map_err(fail)?
        } else {
            let mut b = self.agent.post(&req.url);
            for (k, v) in &req.headers {
                b = b.header(k, v);
            }
            b.send(req.body.as_bytes()).map_err(fail)?
        };
        let status = res.status().as_u16();
        let body = res.body_mut().with_config().limit(MAX_BODY).read_to_string().map_err(fail)?;
        Ok(Response { status, body })
    }
}

/// Recorded replies instead of a network, for tests.
pub mod fake {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::{Http, NetError, Request, Response};

    #[derive(Default)]
    pub struct Fake {
        pub replies: Mutex<VecDeque<Result<Response, NetError>>>,
        pub seen: Mutex<Vec<Request>>,
    }

    impl Fake {
        pub fn with(replies: Vec<Result<Response, NetError>>) -> Self {
            Fake { replies: Mutex::new(replies.into()), seen: Mutex::default() }
        }

        pub fn json(status: u16, body: &str) -> Result<Response, NetError> {
            Ok(Response { status, body: body.to_string() })
        }

        pub fn requests(&self) -> Vec<Request> {
            self.seen.lock().map(|g| g.clone()).unwrap_or_default()
        }
    }

    impl Http for Fake {
        fn send(&self, req: &Request) -> Result<Response, NetError> {
            if let Ok(mut s) = self.seen.lock() {
                s.push(req.clone());
            }
            self.replies.lock().ok().and_then(|mut r| r.pop_front()).unwrap_or(Err(NetError::Other("no recorded reply left".into())))
        }
    }
}
