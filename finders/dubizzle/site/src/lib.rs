pub mod pages;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dubizzle_actions::site::{Found, Photo, Site as Port, SiteError as PortError};
use dubizzle_domain::listing::{Listing, ListingPage};
use dubizzle_domain::search::Search;
use serde_json::Value;
use web::Mismatch;
use web::browser::{Chromium, Door, DoorError, Ready};
use web::client::{Client, ClientError, Files};
use web::limiter::Limiter;
use web::session::Session;

pub const SITE: &str = "https://uae.dubizzle.com";

pub const CHROME: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                         (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

// a wall is read once more through the browser, and the browser's challenge clears itself
const CHALLENGES: u32 = 2;

// pages the finder asks for, most urgent first: a delivery comes before a search read
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Search,
    Listing,
}

// the real page carries Dubizzle's state; a challenge page does not, so the browser waits for its reload
struct Arrived;

impl Ready for Arrived {
    fn ready(&self, html: &str) -> bool {
        !pages::document::is_challenge(html)
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub user_agent: String,
    pub chrome: Option<PathBuf>,
    pub headless: bool,
    pub profile: Option<PathBuf>,
    pub timeout: Duration,
    pub interval: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            user_agent: CHROME.to_owned(),
            chrome: None,
            headless: true,
            profile: None,
            timeout: Duration::from_secs(30),
            interval: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    #[error(transparent)]
    Door(#[from] DoorError),
    #[error(transparent)]
    Files(#[from] ClientError),
    #[error(transparent)]
    Parsed(#[from] Mismatch),
    #[error("dubizzle.com blocked {url}")]
    Blocked { url: String },
    #[error("dubizzle.com challenged {url}, and nothing cleared it")]
    Challenged { url: String },
}

pub struct DubizzleSite {
    session: Session,
    limiter: Limiter<Priority>,
    door: Arc<dyn Door>,
    files: Arc<dyn Files>,
}

impl DubizzleSite {
    pub fn new(config: Config) -> Self {
        let door = Arc::new(Chromium::new(
            config.chrome.clone(),
            config.headless,
            config.user_agent.clone(),
            Arc::new(Arrived),
            config.profile.clone(),
        ));
        let files = Arc::new(Client::new(config.timeout));

        Self::with_ports(config, door, files)
    }

    pub fn with_ports(config: Config, door: Arc<dyn Door>, files: Arc<dyn Files>) -> Self {
        Self {
            session: Session::new(config.user_agent),
            limiter: Limiter::new(config.interval),
            door,
            files,
        }
    }

    pub async fn search(&self, search: &Search, page: u32) -> Result<Found, SiteError> {
        let url = pages::search::url(search, page);
        let state = self.state(&url, Priority::Search).await?;

        Ok(pages::search::read(&state, &url)?)
    }

    pub async fn listing(&self, listing: &Listing) -> Result<Option<ListingPage>, SiteError> {
        let url = listing.url();
        let state = self.state(url, Priority::Listing).await?;

        Ok(pages::listing::read(&state, url)?)
    }

    pub async fn photo(&self, url: &str) -> Result<Photo, SiteError> {
        let image = self.files.fetch(url).await?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }

    async fn state(&self, url: &str, priority: Priority) -> Result<Value, SiteError> {
        let mut walls = 0;

        loop {
            self.limiter.acquire(priority).await;

            let read = self.door.read(url, &self.session).await;

            match read {
                Ok(document) if pages::document::is_block(document.html()) => {
                    return Err(SiteError::Blocked {
                        url: url.to_owned(),
                    });
                }
                Ok(document) if !pages::document::is_challenge(document.html()) => {
                    self.limiter.read().await;
                    return Ok(pages::document::state(document.html(), url)?);
                }
                Ok(_) | Err(DoorError::Challenged { .. }) => walls += 1,
                Err(error) => return Err(SiteError::Door(error)),
            }

            if walls >= CHALLENGES {
                return Err(SiteError::Challenged {
                    url: url.to_owned(),
                });
            }

            self.limiter.challenged().await;
        }
    }
}

#[async_trait]
impl Port for DubizzleSite {
    async fn search(&self, search: &Search, page: u32) -> Result<Found, PortError> {
        DubizzleSite::search(self, search, page).await.map_err(unread)
    }

    async fn listing(&self, listing: &Listing) -> Result<Option<ListingPage>, PortError> {
        DubizzleSite::listing(self, listing).await.map_err(unread)
    }

    async fn photo(&self, url: &str) -> Result<Photo, PortError> {
        DubizzleSite::photo(self, url).await.map_err(unread)
    }
}

fn unread(error: SiteError) -> PortError {
    match error {
        SiteError::Parsed(mismatch) => PortError::Changed {
            reason: mismatch.to_string(),
        },
        other @ (SiteError::Door(_)
        | SiteError::Files(_)
        | SiteError::Blocked { .. }
        | SiteError::Challenged { .. }) => PortError::Unread {
            reason: other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use dubizzle_domain::listing::Aed;
    use dubizzle_domain::search::Section;
    use serde_json::json;
    use tokio::sync::Mutex;

    use super::*;
    use web::client::Image;

    const WALL: &str = "<html><body><h1>Pardon Our Interruption</h1></body></html>";
    const BLOCK: &str =
        "<html><body>Request unsuccessful. Incapsula incident ID: 526000560413522183</body></html>";

    fn config() -> Config {
        Config {
            interval: Duration::from_millis(1),
            ..Config::default()
        }
    }

    fn search_page() -> String {
        let state = json!({
            "props": {"pageProps": {"reduxWrapperActionsGIPP": [{
                "type": "listings/fetchListingDataForQuery/fulfilled",
                "payload": {
                    "hits": [{
                        "uuid": "101",
                        "name": {"en": "Grey corner sofa"},
                        "price": 900,
                        "absolute_url": {"en": "https://dubai.dubizzle.com/classified/101/"}
                    }],
                    "pagination": {"page": 0, "totalPages": 1}
                }
            }]}}
        });

        format!(
            r#"<html><body><script id="__NEXT_DATA__" type="application/json">{state}</script></body></html>"#
        )
    }

    struct FakeDoor {
        documents: Mutex<VecDeque<Result<String, DoorError>>>,
        reads: Mutex<Vec<String>>,
    }

    impl FakeDoor {
        fn new(documents: Vec<Result<String, DoorError>>) -> Self {
            Self {
                documents: Mutex::new(documents.into()),
                reads: Mutex::new(Vec::new()),
            }
        }

        async fn reads(&self) -> Vec<String> {
            self.reads.lock().await.clone()
        }
    }

    #[async_trait]
    impl Door for FakeDoor {
        async fn read(
            &self,
            url: &str,
            _session: &Session,
        ) -> Result<web::client::Document, DoorError> {
            self.reads.lock().await.push(url.to_owned());

            let document = self.documents.lock().await.pop_front().unwrap_or_else(|| {
                Err(DoorError::Challenged {
                    url: url.to_owned(),
                })
            });

            document.map(|html| web::client::Document::new(url.to_owned(), html))
        }
    }

    struct FakeFiles {
        urls: Mutex<Vec<String>>,
    }

    impl FakeFiles {
        fn new() -> Self {
            Self {
                urls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl Files for FakeFiles {
        async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
            self.urls.lock().await.push(url.to_owned());

            Ok(Image::new("image/jpeg", b"photo".to_vec()))
        }
    }

    #[tokio::test]
    async fn a_wall_is_asked_again_through_the_browser_and_the_page_read() {
        let door = Arc::new(FakeDoor::new(vec![Ok(WALL.to_owned()), Ok(search_page())]));
        let site = DubizzleSite::with_ports(config(), door.clone(), Arc::new(FakeFiles::new()));
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);

        let found = DubizzleSite::search(&site, &sofas, 1).await.unwrap();
        let reads = door.reads().await;

        assert_eq!(found.listings()[0].title(), "Grey corner sofa");
        assert_eq!(found.listings()[0].price(), Some(Aed::new(900)));
        assert!(found.is_last());
        assert_eq!(
            reads,
            [
                "https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc",
                "https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc"
            ]
        );
    }

    #[tokio::test]
    async fn a_wall_that_does_not_clear_leaves_the_page_unread() {
        let door = Arc::new(FakeDoor::new(vec![
            Ok(WALL.to_owned()),
            Ok(WALL.to_owned()),
        ]));
        let site = DubizzleSite::with_ports(config(), door, Arc::new(FakeFiles::new()));
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);

        let error = DubizzleSite::search(&site, &sofas, 1).await.unwrap_err();

        assert!(matches!(error, SiteError::Challenged { .. }));
    }

    #[tokio::test]
    async fn a_blocked_page_is_not_asked_again() {
        let door = Arc::new(FakeDoor::new(vec![Ok(BLOCK.to_owned())]));
        let site = DubizzleSite::with_ports(config(), door.clone(), Arc::new(FakeFiles::new()));
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);

        let error = DubizzleSite::search(&site, &sofas, 1).await.unwrap_err();

        assert!(matches!(error, SiteError::Blocked { .. }));
        assert_eq!(door.reads().await.len(), 1);
    }

    #[tokio::test]
    async fn a_photo_comes_through_the_files_port() {
        let files = Arc::new(FakeFiles::new());
        let site =
            DubizzleSite::with_ports(config(), Arc::new(FakeDoor::new(Vec::new())), files.clone());

        let photo =
            DubizzleSite::photo(&site, "https://dbz-images.dubizzle.com/1.jpg").await.unwrap();

        assert_eq!(photo.media_type(), "image/jpeg");
        assert_eq!(photo.bytes(), b"photo");
        assert_eq!(
            *files.urls.lock().await,
            ["https://dbz-images.dubizzle.com/1.jpg"]
        );
    }

    #[tokio::test]
    #[ignore = "reads dubizzle.com through a browser"]
    async fn the_live_site_reads_a_search_its_listing_and_a_photo() {
        let site = DubizzleSite::new(Config::default());
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);

        let found = DubizzleSite::search(&site, &sofas, 1).await.unwrap();
        let listing = found.listings().first().expect("a listing");
        let page = DubizzleSite::listing(&site, listing).await.unwrap().expect("its page");
        let photo = DubizzleSite::photo(&site, &page.photos()[0]).await.unwrap();

        assert!(!page.description().is_empty());
        assert!(!photo.bytes().is_empty());
    }
}
