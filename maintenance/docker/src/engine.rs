use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use maintenance_domain::watch::Sighting;
use reqwest::{Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::logs::{LogStream, logged};

// the Docker engine, read through a socket proxy that lets nothing but reading through: the project's containers,
// what happens to them, and what they log
pub struct DockerEngine {
    address: String,
    project: String,
    // left unwatched: the watch's own service, whose troubles telling would only add to
    unwatched: Vec<String>,
    http: reqwest::Client,
    following: Arc<Mutex<HashSet<String>>>,
}

#[derive(Deserialize)]
struct ContainerIn {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "Labels")]
    labels: HashMap<String, String>,
}

#[derive(Deserialize)]
struct ActorIn {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "Attributes", default)]
    attributes: HashMap<String, String>,
}

#[derive(Deserialize)]
struct EventIn {
    #[serde(rename = "Action")]
    action: String,
    #[serde(rename = "Actor")]
    actor: ActorIn,
    #[serde(with = "time::serde::timestamp")]
    time: OffsetDateTime,
}

#[derive(Debug, thiserror::Error)]
#[error("the Docker engine can't be read at {address}: {reason}")]
pub struct EngineError {
    address: String,
    reason: String,
}

// follows what one container logs for as long as it runs: a stream cut on the way is read on from its last whole line
struct Follower {
    http: reqwest::Client,
    logs: String,
    service: String,
    since: OffsetDateTime,
    sightings: mpsc::Sender<Sighting>,
}

// why a stream of logs is over
enum StreamEnd {
    // the container stopped, or nobody takes the sightings any more
    Done,
    Cut(String),
}

impl Follower {
    async fn run(mut self) {
        loop {
            match self.read().await {
                StreamEnd::Done => return,
                // the proxy cuts a stream quiet for 10 minutes, so for a quiet service this is how it goes
                StreamEnd::Cut(reason) => {
                    debug!(service = self.service, reason, "a log is read on")
                }
            }

            tokio::time::sleep(DockerEngine::PAUSE).await;
        }
    }

    async fn read(&mut self) -> StreamEnd {
        let since = format!(
            "{}.{:09}",
            self.since.unix_timestamp(),
            self.since.nanosecond()
        );
        let request = self.http.get(&self.logs).query(&[
            ("follow", "true"),
            ("stdout", "true"),
            ("stderr", "true"),
            ("timestamps", "true"),
            ("since", &since),
        ]);

        let mut response = match request.send().await {
            Ok(response) if response.status() == StatusCode::NOT_FOUND => return StreamEnd::Done,
            Ok(response) if !response.status().is_success() => {
                return StreamEnd::Cut(format!("the engine answered {}", response.status()));
            }
            Ok(response) => response,
            Err(error) => return StreamEnd::Cut(error.to_string()),
        };

        let mut stream = LogStream::new();
        loop {
            let chunk = match response.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => return StreamEnd::Done,
                Err(error) => return StreamEnd::Cut(error.to_string()),
            };

            for line in stream.lines(&chunk) {
                if let Some(sighting) = logged(&self.service, line.text())
                    && self.sightings.send(sighting).await.is_err()
                {
                    return StreamEnd::Done;
                }

                // the engine gives what was logged at `since` too, so the line itself is stepped over
                self.since = line.at() + time::Duration::NANOSECOND;
            }
        }
    }
}

impl DockerEngine {
    const SERVICE: &str = "com.docker.compose.service";
    // the engine unreachable, it is read again after this
    const PAUSE: Duration = Duration::from_secs(10);

    pub fn new(address: &str, project: &str, unwatched: &[&str]) -> Self {
        Self {
            address: address.trim_end_matches('/').to_owned(),
            project: project.to_owned(),
            unwatched: unwatched.iter().map(|service| (*service).to_owned()).collect(),
            http: reqwest::Client::new(),
            following: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    // watches for good: what each container logs from now on, and what happens to it
    pub async fn watch(&self, sightings: mpsc::Sender<Sighting>) {
        let mut since = OffsetDateTime::now_utc();

        loop {
            match self.containers().await {
                Ok(containers) => {
                    for (container, service) in containers {
                        self.follow(&container, &service, since, &sightings);
                    }
                }
                Err(error) => warn!(%error, "the containers can't be listed yet"),
            }

            match self.events(&mut since, &sightings).await {
                Ok(()) => return,
                Err(error) => warn!(%error, "what happens to the containers can't be read yet"),
            }

            tokio::time::sleep(Self::PAUSE).await;
        }
    }

    // the project's running containers, each with its service
    async fn containers(&self) -> Result<Vec<(String, String)>, EngineError> {
        let filters = format!(
            r#"{{"label":["com.docker.compose.project={}"]}}"#,
            self.project
        );
        let request = self
            .http
            .get(format!("{}/containers/json", self.address))
            .query(&[("filters", filters)]);
        let containers = self.read::<Vec<ContainerIn>>(request.send().await).await?;

        let watched = containers.into_iter().filter_map(|container| {
            let service = container.labels.get(Self::SERVICE)?.clone();

            Some((container.id, service))
        });

        Ok(watched.collect())
    }

    // reads what happens to the containers until the engine stops answering, or nobody takes the sightings
    async fn events(
        &self,
        since: &mut OffsetDateTime,
        sightings: &mpsc::Sender<Sighting>,
    ) -> Result<(), EngineError> {
        let filters = format!(
            r#"{{"type":["container"],"event":["start","kill","die","health_status"],"label":["com.docker.compose.project={}"]}}"#,
            self.project
        );
        let request = self.http.get(format!("{}/events", self.address)).query(&[
            ("since", since.unix_timestamp().to_string()),
            ("filters", filters),
        ]);
        let mut response = self.answered(request.send().await)?;

        // a container killed since it started, however long it took to stop, was stopped by someone
        let mut killed = HashSet::<String>::new();
        let mut line = Vec::new();
        loop {
            let chunk = response.chunk().await.map_err(|error| self.failed(&error.to_string()))?;
            let Some(chunk) = chunk else {
                return Err(self.failed("it stopped telling"));
            };

            for byte in chunk {
                if byte != b'\n' {
                    line.push(byte);
                    continue;
                }

                let event = serde_json::from_slice::<EventIn>(&line);
                line.clear();
                let Ok(event) = event else {
                    continue;
                };
                *since = event.time;

                let Some(service) = event.actor.attributes.get(Self::SERVICE).cloned() else {
                    continue;
                };
                if self.unwatched.contains(&service) {
                    continue;
                }

                let sighting = match event.action.as_str() {
                    "start" => {
                        killed.remove(&event.actor.id);
                        self.follow(&event.actor.id, &service, event.time, sightings);
                        Some(Sighting::Started { service })
                    }
                    "kill" => {
                        killed.insert(event.actor.id);
                        None
                    }
                    "die" if killed.remove(&event.actor.id) => None,
                    "die" => {
                        let exit_code = event
                            .actor
                            .attributes
                            .get("exitCode")
                            .and_then(|code| code.parse().ok());

                        Some(Sighting::Died {
                            service,
                            exit_code: exit_code.unwrap_or(-1),
                        })
                    }
                    "health_status: unhealthy" => Some(Sighting::Unhealthy { service }),
                    "health_status: healthy" => Some(Sighting::Healthy { service }),
                    _ => None,
                };

                if let Some(sighting) = sighting
                    && sightings.send(sighting).await.is_err()
                {
                    return Ok(());
                }
            }
        }
    }

    // a container followed already is left to its follower
    fn follow(
        &self,
        container: &str,
        service: &str,
        since: OffsetDateTime,
        sightings: &mpsc::Sender<Sighting>,
    ) {
        if self.unwatched.iter().any(|unwatched| unwatched == service) {
            return;
        }

        let is_new = self
            .following
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(container.to_owned());
        if !is_new {
            return;
        }

        let follower = Follower {
            http: self.http.clone(),
            logs: format!("{}/containers/{container}/logs", self.address),
            service: service.to_owned(),
            since,
            sightings: sightings.clone(),
        };
        let following = self.following.clone();
        let container = container.to_owned();

        tokio::spawn(async move {
            follower.run().await;

            following.lock().unwrap_or_else(PoisonError::into_inner).remove(&container);
        });
    }

    fn answered(&self, sent: Result<Response, reqwest::Error>) -> Result<Response, EngineError> {
        let response = sent.map_err(|error| self.failed(&error.to_string()))?;

        match response.status().is_success() {
            true => Ok(response),
            false => Err(self.failed(&format!("it answered {}", response.status()))),
        }
    }

    async fn read<In: DeserializeOwned>(
        &self,
        sent: Result<Response, reqwest::Error>,
    ) -> Result<In, EngineError> {
        let response = self.answered(sent)?;

        response.json().await.map_err(|error| self.failed(&error.to_string()))
    }

    fn failed(&self, reason: &str) -> EngineError {
        EngineError {
            address: self.address.clone(),
            reason: reason.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use maintenance_domain::watch::Level;
    use time::macros::datetime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_log_cut_while_it_was_quiet_is_read_on_from_its_last_line_until_the_container_stops()
    {
        let warned = |at: &str, message: &str| {
            let line = format!("{at} {{\"level\":\"WARN\",\"message\":\"{message}\"}}\n");
            let mut frame = vec![1, 0, 0, 0];
            frame.extend_from_slice(&(line.len() as u32).to_be_bytes());
            frame.extend_from_slice(line.as_bytes());

            let mut chunk = format!("{:x}\r\n", frame.len()).into_bytes();
            chunk.extend_from_slice(&frame);
            chunk.extend_from_slice(b"\r\n");
            chunk
        };
        let cut = warned("2026-01-01T10:00:00.500000000Z", "the first trouble");
        let mut ended = warned("2026-01-01T10:20:00.000000000Z", "the second trouble");
        ended.extend_from_slice(b"0\r\n\r\n");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let engine = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in [cut, ended] {
                let (mut connection, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let read = connection.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..read]).into_owned();
                let since = request.split("since=").nth(1).unwrap();
                asked.push(since.split(' ').next().unwrap().to_owned());

                let head = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
                connection.write_all(head).await.unwrap();
                connection.write_all(&answer).await.unwrap();
            }
            asked
        });

        let (seen, mut sightings) = mpsc::channel(16);
        let follower = Follower {
            http: reqwest::Client::new(),
            logs: format!("{address}/containers/shopper-1/logs"),
            service: "shopper".to_owned(),
            since: datetime!(2026-01-01 9:00 UTC),
            sightings: seen,
        };
        follower.run().await;

        let mut told = Vec::new();
        while let Some(sighting) = sightings.recv().await {
            told.push(sighting);
        }
        let trouble = |message: &str| Sighting::Logged {
            service: "shopper".to_owned(),
            level: Level::Warning,
            message: message.to_owned(),
            details: None,
        };

        assert_eq!(
            told,
            [trouble("the first trouble"), trouble("the second trouble")]
        );
        assert_eq!(
            engine.await.unwrap(),
            ["1767258000.000000000", "1767261600.500000001"]
        );
    }
}
