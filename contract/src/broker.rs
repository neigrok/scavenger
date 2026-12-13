use std::io::Read;
use std::time::Duration;

use clients::clients_file::{ClientsFile, Role};
use serde_json::Value;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};
use ureq::http::{Method, Request};
use ureq::{Agent, SendBody};

use crate::checks::ensure_equal;
use crate::errors::ContractError;

pub struct Broker {
    agent: Agent,
    base: String,
    clients: ClientsFile,
}

pub struct Client<'a> {
    broker: &'a Broker,
    bearer: String,
}

pub enum Payload<'a> {
    Empty,
    Json(Value),
    File {
        media_type: &'a str,
        bytes: &'a [u8],
    },
}

pub struct Reply {
    step: String,
    status: u16,
    body: Vec<u8>,
}

impl Broker {
    pub fn new(base: String, clients: ClientsFile) -> Self {
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .into();

        Self {
            agent,
            base,
            clients,
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn seeker(&self, id: &str) -> Result<Client<'_>, ContractError> {
        let token = self.clients.token(id, Role::Seeker)?;

        Ok(Client {
            broker: self,
            bearer: format!("Bearer {token}"),
        })
    }

    pub fn finder(&self, id: &str) -> Result<Client<'_>, ContractError> {
        let token = self.clients.token(id, Role::Finder)?;

        Ok(Client {
            broker: self,
            bearer: format!("Bearer {token}"),
        })
    }

    pub fn clock(&self, step: &str) -> Result<OffsetDateTime, ContractError> {
        let health = self.agent.get(format!("{}/health", self.base)).call().map_err(|source| {
            ContractError::Failed {
                step: step.to_string(),
                source,
            }
        })?;
        let Some(date) = health.headers().get("date").and_then(|date| date.to_str().ok()) else {
            return Err(ContractError::broken(
                step,
                "the broker's time in the Date header of /health".to_string(),
                "no readable Date header".to_string(),
            ));
        };

        let http_date = format_description!(
            "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
        );
        let read = PrimitiveDateTime::parse(date, http_date).map_err(|source| {
            ContractError::UnreadableTime {
                text: date.to_string(),
                source,
            }
        })?;

        Ok(read.assume_utc())
    }

    pub fn healthy(&self) -> bool {
        let health = self.agent.get(format!("{}/health", self.base)).call();

        health.is_ok_and(|response| response.status() == 200)
    }
}

impl Client<'_> {
    pub fn get(&self, step: &str, path: &str) -> Result<Reply, ContractError> {
        self.send(step, Method::GET, path, &Payload::Empty)
    }

    pub fn post(&self, step: &str, path: &str, payload: Payload) -> Result<Reply, ContractError> {
        self.write(step, Method::POST, path, &payload)
    }

    pub fn put(&self, step: &str, path: &str, payload: Payload) -> Result<Reply, ContractError> {
        self.write(step, Method::PUT, path, &payload)
    }

    pub fn delete(&self, step: &str, path: &str) -> Result<Reply, ContractError> {
        self.write(step, Method::DELETE, path, &Payload::Empty)
    }

    pub fn upload_cut_off(
        &self,
        step: &str,
        path: &str,
        media_type: &str,
        body: &mut dyn Read,
    ) -> Result<Reply, ContractError> {
        let failed = |source| ContractError::Failed {
            step: step.to_string(),
            source,
        };

        let request = Request::put(format!("{}{path}", self.broker.base))
            .header("Authorization", &self.bearer)
            .header("Content-Type", media_type)
            .body(SendBody::from_reader(body))
            .map_err(|error| failed(ureq::Error::from(error)))?;
        let mut response = self.broker.agent.run(request).map_err(failed)?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_vec().map_err(failed)?;

        Ok(Reply {
            step: step.to_string(),
            status,
            body,
        })
    }

    fn write(
        &self,
        step: &str,
        method: Method,
        path: &str,
        payload: &Payload,
    ) -> Result<Reply, ContractError> {
        // every write goes twice, as a client whose answer was lost would send it, and wants the same answer
        let first = self.send(step, method.clone(), path, payload)?;

        let repeat_step = format!("{step}, sent again as if its reply was lost");
        let repeat = self.send(&repeat_step, method, path, payload)?;

        let wanted_status = match first.status {
            201 => 200,
            status => status,
        };
        ensure_equal(&repeat_step, wanted_status, repeat.status)?;
        ensure_equal(&repeat_step, first.object()?, repeat.object()?)?;

        Ok(first)
    }

    fn send(
        &self,
        step: &str,
        method: Method,
        path: &str,
        payload: &Payload,
    ) -> Result<Reply, ContractError> {
        let failed = |source| ContractError::Failed {
            step: step.to_string(),
            source,
        };

        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.broker.base))
            .header("Authorization", &self.bearer);
        let bytes = match payload {
            Payload::Empty => Vec::new(),
            Payload::Json(body) => {
                request = request.header("Content-Type", "application/json");
                body.to_string().into_bytes()
            }
            Payload::File { media_type, bytes } => {
                request = request.header("Content-Type", *media_type);
                bytes.to_vec()
            }
        };
        let request = request.body(bytes).map_err(|error| failed(ureq::Error::from(error)))?;

        let mut response = self.broker.agent.run(request).map_err(failed)?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(u64::MAX).read_to_vec();

        Ok(Reply {
            step: step.to_string(),
            status,
            body: body.map_err(failed)?,
        })
    }
}

impl Reply {
    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn checked(self, status: u16) -> Result<Value, ContractError> {
        self.checked_one_of(&[status])
    }

    pub fn checked_one_of(self, statuses: &[u16]) -> Result<Value, ContractError> {
        if !statuses.contains(&self.status) {
            let wanted: Vec<String> = statuses.iter().map(u16::to_string).collect();
            return Err(ContractError::broken(
                &self.step,
                wanted.join(" or "),
                format!("{} {}", self.status, String::from_utf8_lossy(&self.body)),
            ));
        }

        self.json()
    }

    pub fn refused(self, status: u16, code: &str) -> Result<Value, ContractError> {
        let step = self.step.clone();
        let body = self.checked(status)?;

        ensure_equal(&step, Some(code), body["error"].as_str())?;

        Ok(body)
    }

    pub fn file(self) -> Result<Vec<u8>, ContractError> {
        if self.status != 200 {
            return Err(ContractError::broken(
                &self.step,
                "200 and the file's bytes".to_string(),
                format!("{} {}", self.status, String::from_utf8_lossy(&self.body)),
            ));
        }

        Ok(self.body)
    }

    pub fn json(&self) -> Result<Value, ContractError> {
        if self.body.is_empty() {
            return Ok(Value::Null);
        }

        serde_json::from_slice(&self.body).map_err(|error| {
            ContractError::broken(
                &self.step,
                "a JSON body".to_string(),
                format!("{error}: {}", String::from_utf8_lossy(&self.body)),
            )
        })
    }

    fn object(&self) -> Result<Value, ContractError> {
        let mut body = self.json()?;

        if let Some(fields) = body.as_object_mut() {
            fields.remove("events_seq");
            fields.remove("active_offers");
        }

        Ok(body)
    }
}
