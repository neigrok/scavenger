#[derive(Debug, thiserror::Error)]
pub enum ContractError {
    #[error("{step}: wanted {wanted}, got {got}")]
    Broken {
        step: String,
        wanted: String,
        got: String,
    },
    #[error("{step}: the request failed: {source}")]
    Failed {
        step: String,
        #[source]
        source: ureq::Error,
    },
    #[error("the clients file {path} {reason}")]
    Clients { path: String, reason: String },
    #[error("{step}: `docker compose -f {file} restart broker` {reason}")]
    Restart {
        step: String,
        file: String,
        reason: String,
    },
    #[error("a time can't be written: {0}")]
    Time(#[from] time::error::Format),
    #[error("{step}: still waiting after {seconds} s for {what}")]
    TimedOut {
        step: String,
        seconds: u64,
        what: String,
    },
}

impl ContractError {
    pub fn broken(step: &str, wanted: String, got: String) -> Self {
        ContractError::Broken {
            step: step.to_string(),
            wanted,
            got,
        }
    }
}
