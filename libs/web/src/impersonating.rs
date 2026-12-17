use std::time::Duration;

use async_trait::async_trait;
use wreq::redirect;
use wreq_util::emulate::Emulation;

use crate::client::{Api, ClientError, Files, Image, Method, Request, Response};

// the browser a road presents, by name: its TLS hello, its HTTP/2 settings and its headers. Akamai weighs all
// three, so a road that reads a guarded site carries a browser's, not a tool's
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Chrome131,
    Chrome143,
    Chrome124,
    Safari26,
}

impl Profile {
    // the profiles a finder tries in turn: the one that has kept its welcome first
    pub fn preferred() -> [Profile; 4] {
        [
            Profile::Chrome131,
            Profile::Chrome143,
            Profile::Chrome124,
            Profile::Safari26,
        ]
    }

    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "chrome131" => Some(Profile::Chrome131),
            "chrome143" => Some(Profile::Chrome143),
            "chrome124" => Some(Profile::Chrome124),
            "safari26" => Some(Profile::Safari26),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Profile::Chrome131 => "chrome131",
            Profile::Chrome143 => "chrome143",
            Profile::Chrome124 => "chrome124",
            Profile::Safari26 => "safari26",
        }
    }

    fn emulation(self) -> wreq_util::emulate::Profile {
        match self {
            Profile::Chrome131 => Emulation::Chrome131,
            Profile::Chrome143 => Emulation::Chrome143,
            Profile::Chrome124 => Emulation::Chrome124,
            Profile::Safari26 => Emulation::Safari26,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub profile: Profile,
    // every call ends: a site that keeps a connection open is a site the finder stops waiting for
    pub timeout: Duration,
    pub proxy: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profile: Profile::Chrome131,
            timeout: Duration::from_secs(25),
            proxy: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the client could not be built: {reason}")]
    Built { reason: String },
    // a proxy's address can carry its password, and the reason it is turned down quotes the address: neither is
    // told
    #[error(
        "the proxy's address can't be read: it should look like http://user:password@host:port"
    )]
    Proxy,
}

pub struct Client {
    profile: Profile,
    agent: wreq::Client,
}

impl Client {
    pub fn new(config: Config) -> Result<Self, Error> {
        let mut builder = wreq::Client::builder()
            .emulation(config.profile.emulation())
            .redirect(redirect::Policy::limited(5))
            .timeout(config.timeout);

        if let Some(proxy) = &config.proxy {
            let made = wreq::Proxy::all(proxy.as_str()).map_err(|_| Error::Proxy)?;

            builder = builder.proxy(made);
        }

        let agent = builder.build().map_err(|error| Error::Built {
            reason: error.to_string(),
        })?;

        Ok(Self {
            profile: config.profile,
            agent,
        })
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }
}

#[async_trait]
impl Api for Client {
    async fn send(&self, request: Request) -> Result<Response, ClientError> {
        let url = request.url().to_owned();

        let mut asking = match request.method() {
            Method::Get => self.agent.get(request.url()),
            Method::Post => self.agent.post(request.url()),
        };

        for (name, value) in request.headers() {
            asking = asking.header(name.as_str(), value.as_str());
        }

        if let Some(body) = request.body() {
            asking = asking.body(body.to_owned());
        }

        let response = asking.send().await.map_err(|error| ClientError::Unreachable {
            url: url.clone(),
            reason: error.to_string(),
        })?;

        let status = response.status().as_u16();
        let media_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let set_cookies = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .map(str::to_owned)
            .collect();
        let body = response.bytes().await.map_err(|error| ClientError::Unreachable {
            url: url.clone(),
            reason: error.to_string(),
        })?;

        Ok(Response::new(status, &media_type, body.to_vec()).with_set_cookies(set_cookies))
    }
}

#[async_trait]
impl Files for Client {
    async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
        let response =
            self.agent.get(url).header("accept", "image/*,*/*;q=0.8").send().await.map_err(
                |error| ClientError::Unreachable {
                    url: url.to_owned(),
                    reason: error.to_string(),
                },
            )?;

        let status = response.status().as_u16();

        if status != 200 {
            return Err(ClientError::Status {
                url: url.to_owned(),
                code: status,
            });
        }

        let media_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(|value| value.split(';').next().unwrap_or(value).trim())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = response.bytes().await.map_err(|error| ClientError::Unreachable {
            url: url.to_owned(),
            reason: error.to_string(),
        })?;

        Ok(Image::new(&media_type, bytes.to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_answers_to_its_own_name_and_the_ladder_starts_with_the_common_browser() {
        let names = Profile::preferred().map(Profile::name);

        assert_eq!(names, ["chrome131", "chrome143", "chrome124", "safari26"]);
        assert_eq!(
            names.map(|name| Profile::named(name).unwrap().name()),
            names
        );
        assert_eq!(Profile::named("Chrome143").unwrap().name(), "chrome143");
        assert_eq!(Profile::named("netscape"), None);
    }

    #[test]
    fn a_proxy_whose_address_cant_be_read_is_turned_down_without_telling_it() {
        let refused = [
            "john:secret@proxy:99999999",
            "http://john:secret@bad host:1",
        ]
        .map(|proxy| {
            let config = Config {
                proxy: Some(proxy.to_owned()),
                ..Config::default()
            };

            Client::new(config).err().unwrap().to_string()
        });

        let told =
            "the proxy's address can't be read: it should look like http://user:password@host:port";

        assert_eq!(refused, [told, told]);
    }

    #[tokio::test]
    #[ignore = "reads noon.com"]
    async fn the_road_presents_a_browser_noon_answers_even_when_its_pages_would_challenge() {
        let api = "https://www.noon.com/_svc/catalog/api/v3/u/search?q=office%20chair&limit=1";

        for profile in [Profile::Chrome131, Profile::Safari26] {
            let client = Client::new(Config {
                profile,
                ..Config::default()
            })
            .unwrap();

            let response = client.send(Request::get(api)).await.unwrap();

            assert_eq!(response.status(), 200);
            assert_eq!(response.media_type(), "application/json");
            assert!(String::from_utf8_lossy(response.body()).contains("\"hits\""));
            assert!(!response.set_cookies().is_empty());
        }
    }
}
