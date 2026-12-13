use std::io;
use std::net::SocketAddr;

use clients::clients_file::ClientsFileError;
use tracing_subscriber::filter::FromEnvError;
use tracing_subscriber::util::TryInitError;

#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error("RUST_LOG can't be read: {0}")]
    LogFilter(#[from] FromEnvError),
    #[error("logging can't start: {0}")]
    Logging(#[from] TryInitError),
    #[error(transparent)]
    Clients(#[from] ClientsFileError),
    #[error("UI_ORIGINS: {0} isn't an http or https origin like http://127.0.0.1:7701")]
    Origin(String),
    #[error("the HTTP client can't be built: {0}")]
    HttpClient(#[from] reqwest::Error),
    #[error("can't listen on {address}: {source}")]
    Listen {
        address: SocketAddr,
        source: io::Error,
    },
    #[error("can't listen for stop signals: {0}")]
    StopSignals(io::Error),
    #[error("serving stopped: {0}")]
    Serve(#[from] io::Error),
}
