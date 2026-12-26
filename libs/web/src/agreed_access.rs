use std::sync::Arc;

use crate::client::{Api, ClientError, Request, Response};

#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("{url} answers with a challenge, so the site doesn't let the agreed access in")]
    Challenged { url: String },
}

// a site that challenges strangers, asked only as it agreed to: every request carries what it knows us by, and a
// challenge is an answer, never something to get past
pub struct AgreedAccess {
    api: Arc<dyn Api>,
    headers: Vec<(String, String)>,
}

impl AgreedAccess {
    pub fn new(api: Arc<dyn Api>, headers: Vec<(String, String)>) -> Self {
        Self { api, headers }
    }

    pub async fn get(&self, url: &str) -> Result<Response, AccessError> {
        let request = self.headers.iter().fold(Request::get(url), |request, (name, value)| {
            request.with_header(name, value)
        });

        // a walk is hundreds of pages long, so one that is slow once isn't let to lose the rest
        let response = match self.api.send(request.clone()).await {
            Ok(response) => response,
            Err(ClientError::Unreachable { .. }) => self.api.send(request).await?,
            Err(error @ ClientError::Status { .. }) => return Err(error.into()),
        };

        let page = String::from_utf8_lossy(response.body());

        if matches!(response.status(), 403 | 503) && page.contains("challenges.cloudflare.com") {
            return Err(AccessError::Challenged {
                url: url.to_owned(),
            });
        }

        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;

    struct Doorkeeper {
        asked: Mutex<usize>,
    }

    #[async_trait]
    impl Api for Doorkeeper {
        async fn send(&self, request: Request) -> Result<Response, ClientError> {
            *self.asked.lock().unwrap() += 1;

            let is_known =
                request.headers().contains(&("x-partner".to_owned(), "agreed".to_owned()));

            if is_known {
                return Ok(Response::new(200, "text/html", b"cars".to_vec()));
            }

            let challenge = b"<script src=\"https://challenges.cloudflare.com/x.js\">".to_vec();

            Ok(Response::new(403, "text/html", challenge))
        }
    }

    #[tokio::test]
    async fn the_agreed_headers_let_a_request_in() {
        let door = Arc::new(Doorkeeper {
            asked: Mutex::new(0),
        });
        let headers = vec![("x-partner".to_owned(), "agreed".to_owned())];

        let page = AgreedAccess::new(door, headers).get("https://example.com/").await.unwrap();

        assert_eq!(page.body(), b"cars");
    }

    #[tokio::test]
    async fn a_challenge_is_told_and_not_asked_again() {
        let door = Arc::new(Doorkeeper {
            asked: Mutex::new(0),
        });

        let error = AgreedAccess::new(door.clone(), Vec::new())
            .get("https://example.com/")
            .await
            .unwrap_err();

        assert_eq!(
            error.to_string(),
            "https://example.com/ answers with a challenge, so the site doesn't let the agreed access in"
        );
        assert_eq!(*door.asked.lock().unwrap(), 1);
    }
}
