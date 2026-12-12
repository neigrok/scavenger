use async_trait::async_trait;

#[async_trait]
pub trait Broker: Send + Sync {
    async fn log_end(&self) -> Result<Seq, BrokerError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    broker: String,
    client: String,
}

impl Connection {
    pub fn new(broker: String, client: String) -> Self {
        Self { broker, client }
    }

    pub fn broker(&self) -> &str {
        &self.broker
    }

    pub fn client(&self) -> &str {
        &self.client
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seq(u64);

impl Seq {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("the broker at {broker} can't be reached: {reason}")]
    Unreachable { broker: String, reason: String },
    #[error("the broker refuses {client}'s token")]
    TokenRefused { client: String },
    #[error("{code}: {message}")]
    Refused {
        status: u16,
        code: String,
        message: String,
    },
    #[error("the broker's answer to {path} can't be read: {reason}")]
    Unreadable { path: String, reason: String },
}
