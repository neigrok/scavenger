use std::sync::Arc;

use time::OffsetDateTime;
use web::client::{ClientError, Image, Request, Response};
use web::impersonating::Profile;
use web::session::Session;

use crate::road::Road;

// noon sets some cookies on the bare host and some on .noon.com; asking as www carries both
const HOST: &str = "www.noon.com";

// one browser, as noon knows it: by how it speaks and by the cookies noon gave it. The two are never parted: cookies
// sent by a browser they weren't given to are what a guard looks for
pub struct Visitor {
    // which of the site's roads it came by
    place: usize,
    road: Arc<dyn Road>,
    session: Session,
}

impl Visitor {
    pub fn new(place: usize, road: Arc<dyn Road>, session: Session) -> Self {
        Self {
            place,
            road,
            session,
        }
    }

    pub fn place(&self) -> usize {
        self.place
    }

    pub fn profile(&self) -> Profile {
        self.road.profile()
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub async fn send(&self, request: Request) -> Result<Response, ClientError> {
        let request = match self.session.cookie_header(HOST, OffsetDateTime::now_utc()) {
            Some(cookie) => request.with_header("cookie", &cookie),
            None => request,
        };

        let response = self.road.send(request).await?;
        let answered_at = OffsetDateTime::now_utc();

        for cookie in response.set_cookies() {
            self.session.absorb(HOST, cookie, answered_at);
        }

        Ok(response)
    }

    pub async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
        self.road.fetch(url).await
    }
}
