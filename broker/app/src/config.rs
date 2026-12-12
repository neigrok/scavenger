use std::net::SocketAddr;

use clap::Parser;

#[derive(Parser)]
#[command(version, about = "The scavenger order broker")]
pub struct Config {
    #[arg(long, env = "BROKER_LISTEN", default_value = "127.0.0.1:7700")]
    pub listen: SocketAddr,

    #[arg(long, env = "DATABASE_URL")]
    pub database_url: String,
}
