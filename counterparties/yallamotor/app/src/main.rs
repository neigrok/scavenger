use std::path::PathBuf;

use clap::Parser;
use used_cars::serving::{Error, Settings, save_sample};
use yallamotor_site::{MARKET, Site};

#[derive(Parser)]
#[command(about = "Asks yallamotor.com for a page, to see whether it lets the agreed access in")]
struct Cli {
    #[arg(
        long,
        env = "YALLAMOTOR_CONFIG",
        default_value = "counterparties/yallamotor/yallamotor.toml"
    )]
    config: PathBuf,
    #[arg(long, help = "Where the page is saved")]
    sample: PathBuf,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config, MARKET)?;
    let site = Site::new(settings.access()?);

    save_sample(&cli.sample, &site.sample().await?)
}
