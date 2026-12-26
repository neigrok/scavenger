use std::path::PathBuf;

use automall_site::{Config, MARKET, Site};
use clap::Parser;
use used_cars::serving::{Error, Settings, serve};

#[derive(Parser)]
#[command(about = "Finds the used cars the broker's orders ask for on automall.ae")]
struct Cli {
    #[arg(
        long,
        env = "AUTOMALL_CONFIG",
        default_value = "counterparties/automall/automall.toml"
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
