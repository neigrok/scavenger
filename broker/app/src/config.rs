use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(version, about = "The scavenger order broker")]
pub struct Config {
    #[arg(long, env = "BROKER_LISTEN", default_value = "127.0.0.1:7700")]
    pub listen: SocketAddr,

    #[arg(long, env = "DATABASE_URL")]
    pub database_url: String,

    #[arg(long, env = "BROKER_CLIENTS")]
    pub clients: PathBuf,

    #[arg(long, env = "BROKER_FILES")]
    pub files: PathBuf,

    #[arg(long, env = "BROKER_FREE_DISK_FLOOR", default_value_t = 2 * 1024 * 1024 * 1024)]
    pub free_disk_floor: u64,
}
