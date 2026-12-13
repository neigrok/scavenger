use clients::clients_file::ClientsFileError;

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
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error("{step}: `{command}` {reason}")]
    Command {
        step: String,
        command: String,
        reason: String,
    },
    #[error("{text:?} isn't an RFC 3339 time: {source}")]
    UnreadableTime {
        text: String,
        #[source]
        source: time::error::Parse,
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
