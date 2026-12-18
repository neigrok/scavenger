use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use clients::clients_file::ClientsFile;
use noon_site::Profile;
use serde::Deserialize;

use crate::error::Error;

#[derive(Parser)]
#[command(about = "Finds what the broker's orders ask for on noon.com")]
pub struct Cli {
    #[arg(
        long,
        env = "NOON_CONFIG",
        default_value = "counterparties/noon/noon.toml"
    )]
    pub config: PathBuf,
}

// noon.toml: the broker, the model, the browser profiles the site presents, and how often the searches are run.
// The environment says only where things are, as a container's differ: NOON_DATABASE, NOON_COOKIES,
// NOON_SOLVER_KEY, NOON_PROXY, BROKER_URL and BROKER_CLIENTS
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    broker: Option<String>,
    clients: Option<PathBuf>,
    client: Option<String>,
    database: Option<PathBuf>,
    cookies: Option<PathBuf>,
    solver_key: Option<String>,
    profile: Option<String>,
    proxy: Option<String>,
    llm_key: Option<String>,
    order_model: Option<String>,
    fallback_model: Option<String>,
    search_every_minutes: Option<u64>,
}

// what the counterparty runs with: a place from the environment first, then noon.toml, then its default
pub struct Settings {
    path: PathBuf,
    file: ConfigFile,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let unreadable = |reason: String| Error::Config {
            path: path.display().to_string(),
            reason,
        };

        let file = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| unreadable(error.to_string()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => ConfigFile::default(),
            Err(error) => return Err(unreadable(error.to_string())),
        };

        Ok(Self {
            path: path.to_owned(),
            file,
        })
    }

    pub fn broker(&self) -> String {
        let from_env = std::env::var("BROKER_URL").ok();

        from_env.or(self.file.broker.clone()).unwrap_or_else(|| "http://127.0.0.1:7700".to_owned())
    }

    pub fn clients(&self) -> PathBuf {
        let from_env = std::env::var("BROKER_CLIENTS").ok().map(PathBuf::from);

        from_env
            .or(self.file.clients.clone())
            .unwrap_or_else(|| PathBuf::from("infra/clients.toml"))
    }

    pub fn client(&self) -> String {
        self.file.client.clone().unwrap_or_else(|| "noon".to_owned())
    }

    // the counterparty's token, from the broker's own clients file
    pub fn broker_token(&self) -> Result<String, Error> {
        let clients = ClientsFile::read(&self.clients())?;
        let token = clients.token(&self.client())?;

        Ok(token.to_owned())
    }

    pub fn database(&self) -> PathBuf {
        let from_env = std::env::var("NOON_DATABASE").ok().map(PathBuf::from);

        from_env.or(self.file.database.clone()).unwrap_or_else(|| PathBuf::from("data/noon.db"))
    }

    // the jar the site's answers fill: kept beside the answers, so a restart asks no more than it must
    pub fn cookies(&self) -> PathBuf {
        let from_env = std::env::var("NOON_COOKIES").ok().map(PathBuf::from);

        from_env
            .or(self.file.cookies.clone())
            .unwrap_or_else(|| PathBuf::from("data/noon-cookies.json"))
    }

    // 2captcha's key, for the image captcha noon may show instead of its behavioral page
    pub fn solver_key(&self) -> Option<String> {
        std::env::var("NOON_SOLVER_KEY").ok().or_else(|| self.file.solver_key.clone())
    }

    // the browser the site presents first, then the rest of the ladder: a challenged profile steps back
    pub fn profiles(&self) -> Result<Vec<Profile>, Error> {
        let named = std::env::var("NOON_PROFILE").ok().or_else(|| self.file.profile.clone());

        let first = match named.as_deref() {
            Some(name) => Profile::named(name).ok_or_else(|| Error::Profile {
                name: name.to_owned(),
                known: Profile::preferred().map(Profile::name).join(", "),
            })?,
            None => Profile::Chrome131,
        };

        let mut profiles = vec![first];

        for profile in Profile::preferred() {
            if profile != first {
                profiles.push(profile);
            }
        }

        Ok(profiles)
    }

    // a proxy, for a network noon won't take at all: a container's address may be one it tarpits
    pub fn proxy(&self) -> Option<String> {
        std::env::var("NOON_PROXY").ok().or_else(|| self.file.proxy.clone())
    }

    pub fn llm_key(&self) -> Result<String, Error> {
        self.file.llm_key.clone().ok_or_else(|| Error::Missing {
            key: "llm_key",
            path: self.path.display().to_string(),
        })
    }

    pub fn order_model(&self) -> String {
        self.file.order_model.clone().unwrap_or_else(|| "claude-opus-5-5".to_owned())
    }

    pub fn fallback_model(&self) -> String {
        self.file.fallback_model.clone().unwrap_or_else(|| "claude-sonnet-5-5".to_owned())
    }

    pub fn search_every(&self) -> Duration {
        Duration::from_secs(self.file.search_every_minutes.unwrap_or(60) * 60)
    }
}
