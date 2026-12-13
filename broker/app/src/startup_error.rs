use std::io;
use std::net::SocketAddr;

use std::path::PathBuf;

use broker_actions::files::FileStoreError;
use broker_actions::slots::delete_stray_files::DeleteStrayFilesError;
use broker_api::ClientsError;
use broker_store::DatabaseError;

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
    Database(#[from] DatabaseError),
    #[error(transparent)]
    ClientsFile(#[from] ClientsFileError),
    #[error("{}: {source}", .path.display())]
    Clients { path: PathBuf, source: ClientsError },
    #[error("can't keep files in {}: {source}", .folder.display())]
    Files {
        folder: PathBuf,
        source: FileStoreError,
    },
    #[error("can't delete the files a crash left unrecorded: {0}")]
    StrayFiles(#[from] DeleteStrayFilesError),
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
