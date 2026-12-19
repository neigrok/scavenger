use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reddit_actions::reddit::{Reddit, RedditError};
use reddit_domain::thread::{Found, Thread};
use tokio::sync::{Mutex, Semaphore};
use tokio::time::Instant;

use crate::wire::{ListingIn, PostIn, ThreadIn, TokenIn};

// the app's own credentials, as Reddit issued them, and the name it is known by
pub struct App {
    pub id: String,
    pub secret: String,
    pub user_agent: String,
}

struct Token {
    bearer: String,
    until: Instant,
}

// Reddit through its API, as an app reading on nobody's behalf: a token asked for with the app's id and secret, kept
// until shortly before it ends
pub struct RedditApi {
    app: App,
    agent: ureq::Agent,
    token: Mutex<Option<Token>>,
    // Reddit allows an app about a hundred requests a minute, for all orders together
    at_once: Semaphore,
}

impl RedditApi {
    const TOKENS: &str = "https://www.reddit.com/api/v1/access_token";
    const API: &str = "https://oauth.reddit.com";
    const AT_ONCE: usize = 4;
    // what a search shows, of which the shortlist takes its own
    const RESULTS: &str = "25";
    // the comments of a thread, and how deep its replies go, as Reddit ranks them
    const COMMENTS: &str = "100";
    const DEPTH: &str = "5";
    // a request that takes longer has stalled
    const PATIENCE: Duration = Duration::from_secs(30);
    // a token is asked for again this long before it ends
    const MARGIN: Duration = Duration::from_secs(60);

    pub fn new(app: App) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Self::PATIENCE))
            .build()
            .new_agent();

        Self {
            app,
            agent,
            token: Mutex::new(None),
            at_once: Semaphore::new(Self::AT_ONCE),
        }
    }

    // what the API answers a path with, as the app: the token is asked for first when there is none left
    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, RedditError> {
        let _turn =
            self.at_once.acquire().await.map_err(|error| RedditError::new(&error.to_string()))?;

        let mut token = self.token.lock().await;
        let bearer = match token.as_ref().filter(|token| token.until > Instant::now()) {
            Some(token) => token.bearer.clone(),
            None => {
                let asked = self.ask_token().await?;
                let bearer = asked.bearer().to_owned();
                *token = Some(Token {
                    bearer: bearer.clone(),
                    until: Instant::now() + asked.lasts().saturating_sub(Self::MARGIN),
                });
                bearer
            }
        };
        drop(token);

        let agent = self.agent.clone();
        let url = format!("{}{path}", Self::API);
        let query = query
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect::<Vec<_>>();
        let user_agent = self.app.user_agent.clone();
        let answered = tokio::task::spawn_blocking(move || {
            let mut response = agent
                .get(&url)
                .query_pairs(query.iter().map(|(key, value)| (key.as_str(), value.as_str())))
                .header("Authorization", &format!("bearer {bearer}"))
                .header("User-Agent", &user_agent)
                .call()?;
            let status = response.status().as_u16();
            let body = response.body_mut().read_to_vec()?;

            Ok::<_, ureq::Error>((status, body))
        })
        .await
        .map_err(|error| RedditError::new(&error.to_string()))?;
        let (status, body) = answered
            .map_err(|error| RedditError::new(&format!("{path} gave no answer: {error}")))?;

        match status {
            200 => Ok(body),
            401 => {
                *self.token.lock().await = None;
                Err(RedditError::new(&format!(
                    "{path} refused the app's token, 401: a new one is asked for next time"
                )))
            }
            429 => Err(RedditError::new(&format!(
                "{path} answered too many requests, 429"
            ))),
            status => Err(RedditError::new(&format!("{path} answered {status}"))),
        }
    }

    // a token for the app alone: Reddit gives no refresh, so a new one is asked for each time
    pub async fn ask_token(&self) -> Result<TokenIn, RedditError> {
        let agent = self.agent.clone();
        let credentials = STANDARD.encode(format!("{}:{}", self.app.id, self.app.secret));
        let user_agent = self.app.user_agent.clone();
        let answered = tokio::task::spawn_blocking(move || {
            let mut response = agent
                .post(Self::TOKENS)
                .header("Authorization", &format!("Basic {credentials}"))
                .header("User-Agent", &user_agent)
                .send_form([("grant_type", "client_credentials")])?;
            let status = response.status().as_u16();
            let body = response.body_mut().read_to_vec()?;

            Ok::<_, ureq::Error>((status, body))
        })
        .await
        .map_err(|error| RedditError::new(&error.to_string()))?;
        let (status, body) = answered
            .map_err(|error| RedditError::new(&format!("a token can't be asked for: {error}")))?;

        match status {
            200 => serde_json::from_slice::<TokenIn>(&body).map_err(|error| {
                RedditError::new(&format!("the token Reddit gave doesn't read: {error}"))
            }),
            401 => Err(RedditError::new(
                "the app's id and secret are refused, 401: check reddit_id and reddit_secret",
            )),
            status => Err(RedditError::new(&format!("a token is refused, {status}"))),
        }
    }
}

#[async_trait]
impl Reddit for RedditApi {
    async fn search(&self, query: &str) -> Result<Vec<Found>, RedditError> {
        let body = self
            .get(
                "/search",
                &[
                    ("q", query),
                    ("sort", "relevance"),
                    ("t", "all"),
                    ("type", "link"),
                    ("limit", Self::RESULTS),
                    ("raw_json", "1"),
                ],
            )
            .await?;

        let listing = serde_json::from_slice::<ListingIn<PostIn>>(&body).map_err(|error| {
            RedditError::new(&format!("the search for {query:?} doesn't read: {error}"))
        })?;

        Ok(listing.found())
    }

    async fn read(&self, found: &Found) -> Result<Thread, RedditError> {
        let id = found.id().as_str();
        let body = self
            .get(
                &format!("/comments/{id}"),
                &[
                    ("sort", "top"),
                    ("limit", Self::COMMENTS),
                    ("depth", Self::DEPTH),
                    ("raw_json", "1"),
                ],
            )
            .await?;

        let thread = serde_json::from_slice::<ThreadIn>(&body)
            .map_err(|error| RedditError::new(&format!("thread {id} doesn't read: {error}")))?;

        thread
            .thread(found)
            .ok_or_else(|| RedditError::new(&format!("thread {id} came without its post")))
    }
}
