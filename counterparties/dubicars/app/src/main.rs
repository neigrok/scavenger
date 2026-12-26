use std::path::PathBuf;

use clap::Parser;
use dubicars_site::{MARKET, Site};
use used_cars::serving::{Error, Settings, save_sample, serve};

#[derive(Parser)]
#[command(about = "Finds the used cars the broker's orders ask for on dubicars.com")]
struct Cli {
    #[arg(
        long,
        env = "DUBICARS_CONFIG",
        default_value = "counterparties/dubicars/dubicars.toml"
    )]
    config: PathBuf,
    #[arg(
        long,
        help = "Only ask for one page, to see whether the site lets the agreed access in, and save it here"
    )]
    sample: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let cli = Cli::parse();
    let settings = Settings::read(&cli.config, MARKET)?;
    let site = Site::new(settings.access()?);

    match cli.sample {
        Some(path) => save_sample(&path, &site.sample().await?),
        None => serve(&settings, &site).await,
    }
}
