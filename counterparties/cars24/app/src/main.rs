use std::path::PathBuf;

use cars24_site::{Config, MARKET, Site};
use clap::Parser;
use used_cars::serving::{Error, Settings, serve};

#[derive(Parser)]
#[command(about = "Finds the used cars the broker's orders ask for on cars24.ae")]
struct Cli {
    #[arg(
        long,
        env = "CARS24_CONFIG",
        default_value = "counterparties/cars24/cars24.toml"
    )]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config, MARKET)?;
    let site = Site::new(Config::default());

    serve(&settings, &site).await
}
