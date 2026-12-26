use std::path::PathBuf;

use clap::Parser;
use used_cars::serving::{Error, Settings, save_sample, serve};
use yallamotor_site::{MARKET, Site};

#[derive(Parser)]
#[command(about = "Finds the used cars the broker's orders ask for on yallamotor.com")]
struct Cli {
    #[arg(
        long,
        env = "YALLAMOTOR_CONFIG",
        default_value = "counterparties/yallamotor/yallamotor.toml"
    )]
    config: PathBuf,
    #[arg(
        long,
        help = "Only ask for one page, to see whether the site lets the client in, and save it here"
    )]
    sample: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config, MARKET)?;
    let site = Site::new(settings.access()?)?;

    match cli.sample {
        Some(path) => save_sample(&path, &site.sample().await?),
        None => serve(&settings, &site).await,
    }
}
