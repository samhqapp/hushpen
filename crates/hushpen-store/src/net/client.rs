//! The HTTP calls of the phone core: the online model a person set up, and the GIF search. The
//! phone crate builds the requests and reads the answers. It opens no connection itself.

use super::policy::Policy;
use std::time::Duration;

/// Preview files the keyboard loads at the same time.
pub const GIF_CONNECTIONS: usize = 6;
const GIF_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const GIF_TIMEOUT: Duration = Duration::from_secs(12);

/// Why there is no answer. It never holds the URL, which can carry a key or the words of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The host is not one this client may talk to. No connection was opened.
    Blocked,
    Timeout,
    TooLarge,
    Unreachable,
}

pub struct Answer {
    pub status: u16,
    /// Seconds from a `Retry-After` header.
    pub retry_after: Option<u32>,
    /// Empty when the status is not a success.
    pub body: Vec<u8>,
}

pub struct Client {
    agent: ureq::Agent,
    /// The only hosts it talks to. `None` for an endpoint, whose address the person typed.
    hosts: Option<Policy>,
}

impl Client {
    pub fn endpoint(https_only: bool, timeout: Duration) -> Self {
        // Purpose::Endpoint. Host: the address from Settings.
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .https_only(https_only)
            .proxy(None)
            .timeout_global(Some(timeout))
            .user_agent(format!("Hushpen/{}", hushpen_core::BUILD_VERSION))
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
            hosts: None,
        }
    }

    /// Keep one for as long as the search is open: a new client has no open connections.
    pub fn gifs(hosts: Policy) -> Self {
        // Purpose::GifSearch. Hosts: api.klipy.com, then its static hosts.
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .https_only(hosts.https_only())
            .proxy(None)
            .timeout_connect(Some(GIF_CONNECT_TIMEOUT))
            .timeout_global(Some(GIF_TIMEOUT))
            .max_idle_connections(GIF_CONNECTIONS + 2)
            .max_idle_connections_per_host(GIF_CONNECTIONS)
            .max_idle_age(Duration::from_secs(30))
            .user_agent("Hushpen")
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
            hosts: Some(hosts),
        }
    }

    pub fn get(
        &self,
        url: &str,
        query: &[(&str, &str)],
        key: Option<&str>,
        limit: u64,
    ) -> Result<Answer, Failure> {
        self.check(url)?;
        let mut request = self.agent.get(url).query_pairs(query.iter().copied());
        if let Some(key) = key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        read(request.call(), limit)
    }

    pub fn post(
        &self,
        url: &str,
        kind: &str,
        key: Option<&str>,
        body: Vec<u8>,
        limit: u64,
    ) -> Result<Answer, Failure> {
        self.check(url)?;
        let mut request = self.agent.post(url).header("Content-Type", kind);
        if let Some(key) = key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        read(request.send(body), limit)
    }

    fn check(&self, url: &str) -> Result<(), Failure> {
        match &self.hosts {
            Some(hosts) => hosts
                .check_start(url)
                .map(drop)
                .map_err(|_| Failure::Blocked),
            None => Ok(()),
        }
    }
}

fn read(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    limit: u64,
) -> Result<Answer, Failure> {
    let mut response = response.map_err(failure)?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok()?.trim().parse().ok());
    let body = if (200..300).contains(&status) {
        response
            .body_mut()
            .with_config()
            // ureq already calls a body of exactly the limit too large.
            .limit(limit + 1)
            .read_to_vec()
            .map_err(failure)?
    } else {
        Vec::new()
    };
    Ok(Answer {
        status,
        retry_after,
        body,
    })
}

fn failure(error: ureq::Error) -> Failure {
    match error {
        ureq::Error::Timeout(_) => Failure::Timeout,
        ureq::Error::BodyExceedsLimit(_) => Failure::TooLarge,
        _ => Failure::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{TestServer, respond, respond_open};
    use super::*;

    fn failed(answer: Result<Answer, Failure>) -> Failure {
        answer.map(|answer| answer.status).unwrap_err()
    }

    #[test]
    fn a_gif_client_refuses_other_hosts_and_follows_no_redirect() {
        let server = TestServer::start(|request, stream| {
            let to = [("Location", "http://127.0.0.1:1/elsewhere".to_owned())];
            match request.path.as_str() {
                "/moved" => respond(stream, "302 Found", &to, b"moved"),
                _ => respond(stream, "200 OK", &[], &[7; 4096]),
            }
        });
        let real = Client::gifs(Policy::gif_search());
        assert_eq!(
            failed(real.get(&server.url("/file"), &[], None, 10)),
            Failure::Blocked
        );
        assert!(server.seen().is_empty());

        let client = Client::gifs(Policy::loopback());
        let moved = client.get(&server.url("/moved"), &[], None, 10).unwrap();
        assert_eq!((moved.status, moved.body.len()), (302, 0));
        assert_eq!(
            failed(client.get(&server.url("/file"), &[], None, 4095)),
            Failure::TooLarge
        );
        let whole = client.get(&server.url("/file"), &[], None, 4096).unwrap();
        assert_eq!(whole.body, [7; 4096]);
        drop(server);
    }

    #[test]
    fn previews_loaded_together_reuse_their_connections() {
        let server = TestServer::keep_alive(|_, stream| {
            std::thread::sleep(Duration::from_millis(20));
            respond_open(stream, "200 OK", &[], &[1; 20_000]);
        });
        let client = Client::gifs(Policy::loopback());
        for _ in 0..4 {
            std::thread::scope(|scope| {
                for at in 0..GIF_CONNECTIONS {
                    let url = server.url(&format!("/{at}.webp"));
                    let client = &client;
                    scope.spawn(move || client.get(&url, &[], None, 20_000).unwrap());
                }
            });
        }
        assert_eq!(server.seen().len(), 4 * GIF_CONNECTIONS);
        assert!(server.connections() <= GIF_CONNECTIONS);
    }

    #[test]
    fn an_answer_that_is_no_success_brings_its_wait_and_no_body() {
        let server = TestServer::start(|_, stream| {
            let wait = [("Retry-After", "90".to_owned())];
            respond(stream, "429 Too Many Requests", &wait, b"slow down");
        });
        let client = Client::gifs(Policy::loopback());
        let answer = client.get(&server.url("/"), &[], None, 1).unwrap();
        assert_eq!((answer.status, answer.retry_after), (429, Some(90)));
        assert!(answer.body.is_empty());
    }
}
