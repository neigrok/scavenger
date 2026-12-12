use reqwest::Url;

use crate::startup_error::StartupError;

pub struct UiOrigins(Vec<Url>);

impl UiOrigins {
    pub fn new(origins: Vec<Url>) -> Result<Self, StartupError> {
        let not_an_origin = origins.iter().find(|origin| {
            let web = matches!(origin.scheme(), "http" | "https");
            !web || origin.host().is_none() || origin.path() != "/" || origin.query().is_some()
        });

        match not_an_origin {
            Some(origin) => Err(StartupError::Origin(origin.to_string())),
            None => Ok(Self(origins)),
        }
    }

    pub fn admits_host(&self, host: &str) -> bool {
        self.0.iter().any(|origin| origin.authority().eq_ignore_ascii_case(host))
    }

    pub fn admits_origin(&self, origin: &str) -> bool {
        self.0.iter().any(|ui| ui.origin().ascii_serialization() == origin)
    }

    pub fn listed(&self) -> String {
        let origins: Vec<String> =
            self.0.iter().map(|origin| origin.origin().ascii_serialization()).collect();

        origins.join(", ")
    }
}
