pub mod agreed_access;
pub mod browser;
pub mod cdp;
pub mod client;
pub mod flight;
#[cfg(feature = "impersonating")]
pub mod impersonating;
pub mod limiter;
pub mod session;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{url} no longer parses: {what}")]
pub struct Mismatch {
    url: String,
    what: String,
}

impl Mismatch {
    pub fn new(url: &str, what: impl Into<String>) -> Self {
        Self {
            url: url.to_owned(),
            what: what.into(),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn what(&self) -> &str {
        &self.what
    }
}
