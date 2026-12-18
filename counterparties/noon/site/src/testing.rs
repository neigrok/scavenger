use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Mutex;
use web::client::{ClientError, Image, Request, Response};
use web::impersonating::Profile;

use crate::road::Road;
use crate::solver::{Solver, SolverError};

// a road that answers what a test scripts it, and remembers what it was asked
#[derive(Clone)]
pub struct FakeRoad {
    profile: Profile,
    answers: Arc<Mutex<VecDeque<Response>>>,
    set_cookie: Arc<Mutex<Option<String>>>,
    always_challenged: Arc<Mutex<bool>>,
    unanswered: Arc<Mutex<bool>>,
    takes: Arc<Mutex<Duration>>,
    pub asked: Arc<Mutex<Vec<String>>>,
    pub cookie_headers: Arc<Mutex<Vec<Option<String>>>>,
    pub fetched: Arc<Mutex<Vec<String>>>,
}

impl FakeRoad {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            answers: Arc::new(Mutex::new(VecDeque::new())),
            set_cookie: Arc::new(Mutex::new(None)),
            always_challenged: Arc::new(Mutex::new(false)),
            unanswered: Arc::new(Mutex::new(false)),
            takes: Arc::new(Mutex::new(Duration::ZERO)),
            asked: Arc::new(Mutex::new(Vec::new())),
            cookie_headers: Arc::new(Mutex::new(Vec::new())),
            fetched: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn answer(&self, response: Response) {
        self.answers.lock().await.push_back(response);
    }

    pub async fn status(&self, code: u16, body: &str) {
        self.answer(Response::new(
            code,
            "application/json",
            body.as_bytes().to_vec(),
        ))
        .await;
    }

    // every answer carries this set-cookie, as a site's first does
    pub async fn cookie(&self, set_cookie: &str) {
        *self.set_cookie.lock().await = Some(set_cookie.to_owned());
    }

    // no answer past what is scripted is a page: every catalog call meets Akamai's challenge
    pub async fn always_challenges(&self) {
        *self.always_challenged.lock().await = true;
    }

    pub async fn takes(&self, time: Duration) {
        *self.takes.lock().await = time;
    }

    // every call is left without an answer, as by a site that won't say no
    pub async fn never_answers(&self) {
        *self.unanswered.lock().await = true;
    }
}

#[async_trait]
impl Road for FakeRoad {
    fn profile(&self) -> Profile {
        self.profile
    }

    async fn send(&self, request: Request) -> Result<Response, ClientError> {
        self.asked.lock().await.push(request.url().to_owned());

        let cookie = request
            .headers()
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("cookie"))
            .map(|(_, value)| value.clone());

        self.cookie_headers.lock().await.push(cookie);

        let takes = *self.takes.lock().await;
        tokio::time::sleep(takes).await;

        if *self.unanswered.lock().await {
            return Err(ClientError::Unreachable {
                url: request.url().to_owned(),
                reason: "it timed out".to_owned(),
            });
        }

        // the jar's own pages are not what a test scripts: only the catalog's answers are
        let response = if !request.url().contains("/_svc/") {
            Response::new(200, "text/html", b"<html>home</html>".to_vec())
        } else {
            let scripted = self.answers.lock().await.pop_front();

            match scripted {
                Some(response) => response,
                None if *self.always_challenged.lock().await => behavioral(),
                None => listed("anything"),
            }
        };

        Ok(match &*self.set_cookie.lock().await {
            Some(cookie) => response.with_set_cookies(vec![cookie.clone()]),
            None => response,
        })
    }

    async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
        self.fetched.lock().await.push(url.to_owned());

        Ok(Image::new("image/png", b"captcha".to_vec()))
    }
}

#[derive(Clone)]
pub struct FakeSolver {
    pub images: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl FakeSolver {
    pub fn new() -> Self {
        Self {
            images: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl Solver for FakeSolver {
    async fn image(&self, image: &[u8]) -> Result<String, SolverError> {
        self.images.lock().await.push(image.to_vec());

        Ok("w9h5k".to_owned())
    }
}

pub fn answer(code: u16, html: &str) -> Response {
    Response::new(code, "text/html", html.as_bytes().to_vec())
}

pub fn behavioral() -> Response {
    answer(
        200,
        r#"<script src="/ucbpz/U/ZJ/z_5s/8z49V6X4/JVEJpJNau5/MFQdMCIrCgc/d3Vpc1/4rfjF9AQ?v=x"></script>
        <div id="sec-if-cpt-container" role="main" style="display: none"></div>"#,
    )
}

pub fn listed(words: &str) -> Response {
    let body = format!(
        r#"{{"nbHits":1,"hits":[{{"sku":"Z34A2D5A0CF36C8702691Z","name":"{words}","url":"office-chair","offer_code":"offer-1","price":249.9,"sale_price":null,"is_buyable":true}}]}}"#
    );

    Response::new(200, "application/json", body.into_bytes())
}
