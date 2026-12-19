use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use maintenance_domain::watch::Sighting;
use reqwest::Response;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tracing::warn;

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
    time: i64,
}

#[derive(Debug, thiserror::Error)]
#[error("the Docker engine can't be read at {address}: {reason}")]
pub struct EngineError {
    address: String,
    reason: String,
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
        let mut since = OffsetDateTime::now_utc().unix_timestamp();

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
        since: &mut i64,
        sightings: &mpsc::Sender<Sighting>,
    ) -> Result<(), EngineError> {
        let filters = format!(
            r#"{{"type":["container"],"event":["start","kill","die","health_status"],"label":["com.docker.compose.project={}"]}}"#,
            self.project
        );
        let request = self
            .http
            .get(format!("{}/events", self.address))
            .query(&[("since", since.to_string()), ("filters", filters)]);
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

    // reads what a container logs from `since` on, until it stops; a container followed already is left to that
    fn follow(
        &self,
        container: &str,
        service: &str,
        since: i64,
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

        let request =
            self.http.get(format!("{}/containers/{container}/logs", self.address)).query(&[
                ("follow", "true"),
                ("stdout", "true"),
                ("stderr", "true"),
                ("since", &since.to_string()),
            ]);
        let following = self.following.clone();
        let container = container.to_owned();
        let service = service.to_owned();
        let sightings = sightings.clone();

        tokio::spawn(async move {
            let mut logs = LogStream::new();

            if let Ok(mut response) = request.send().await {
                while let Ok(Some(chunk)) = response.chunk().await {
                    let lines = logs.lines(&chunk);
                    let seen = lines.iter().filter_map(|line| logged(&service, line));

                    for sighting in seen.collect::<Vec<_>>() {
                        if sightings.send(sighting).await.is_err() {
                            break;
                        }
                    }
                }
            }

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
