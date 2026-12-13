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
use web::client::{Client, ClientError, Document, Files};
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

// what Dubizzle answers is the page, whatever its status, unless it's a challenge: the browser waits for its reload
struct Arrived;

impl Ready for Arrived {
    fn ready(&self, document: &Document) -> bool {
        !pages::document::is_challenge(document.html())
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
    #[error("dubizzle.com answered {url} with {code}")]
    Answered { url: String, code: u16 },
    #[error("dubizzle.com blocked {url}")]
    Blocked { url: String },
    #[error("dubizzle.com challenged {url}, and nothing cleared it")]
    Challenged { url: String },
}

impl From<SiteError> for PortError {
    fn from(error: SiteError) -> Self {
        match error {
            SiteError::Parsed(mismatch) => PortError::Changed {
                reason: mismatch.to_string(),
            },
            other @ (SiteError::Door(_)
            | SiteError::Files(_)
            | SiteError::Answered { .. }
            | SiteError::Blocked { .. }
            | SiteError::Challenged { .. }) => PortError::Unread {
                reason: other.to_string(),
            },
        }
    }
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

        let Some(state) = self.state(&url, Priority::Search).await? else {
            let mismatch =
                Mismatch::new(&url, "a page of results, where Dubizzle has no such page");

            return Err(SiteError::Parsed(mismatch));
        };

        Ok(pages::search::read(&state, &url, page)?)
    }

    pub async fn listing(&self, listing: &Listing) -> Result<Option<ListingPage>, SiteError> {
        let url = listing.url();

        let Some(state) = self.state(url, Priority::Listing).await? else {
            return Ok(None);
        };

        Ok(pages::listing::read(&state, url)?)
    }

    pub async fn photo(&self, url: &str) -> Result<Photo, SiteError> {
        let image = self.files.fetch(url).await?;

        Ok(Photo::new(image.media_type(), image.bytes().to_vec()))
    }

    // the state a page carries once its challenge clears, or None where Dubizzle answers that it has no such page.
    // A block, like a challenge, slows every read after it
    async fn state(&self, url: &str, priority: Priority) -> Result<Option<Value>, SiteError> {
        let mut walls = 0;

        loop {
            self.limiter.acquire(priority).await;

            let read = self.door.read(url, &self.session).await;

            match read {
                Ok(document) if pages::document::is_block(document.html()) => {
                    self.limiter.challenged().await;

                    return Err(SiteError::Blocked {
                        url: url.to_owned(),
                    });
                }
                Ok(document) if !pages::document::is_challenge(document.html()) => {
                    self.limiter.read().await;

                    return match document.status() {
                        200 => Ok(Some(pages::document::state(document.html(), url)?)),
                        404 | 410 => Ok(None),
                        code => Err(SiteError::Answered {
                            url: url.to_owned(),
                            code,
                        }),
                    };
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
        Ok(DubizzleSite::search(self, search, page).await?)
    }

    async fn listing(&self, listing: &Listing) -> Result<Option<ListingPage>, PortError> {
        Ok(DubizzleSite::listing(self, listing).await?)
    }

    async fn photo(&self, url: &str) -> Result<Photo, PortError> {
        Ok(DubizzleSite::photo(self, url).await?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use dubizzle_domain::listing::{Aed, ListingId};
    use dubizzle_domain::search::{Emirate, Section};
    use serde_json::json;
    use tokio::sync::Mutex;

    use super::*;
    use web::client::Image;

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

    fn sofas() -> Search {
        Search::new(Section::Classifieds, "corner sofa", None, None)
    }

    struct FakeDoor {
        answers: Mutex<VecDeque<(u16, String)>>,
        reads: Mutex<Vec<String>>,
    }

    impl FakeDoor {
        fn new(answers: Vec<(u16, String)>) -> Self {
            Self {
                answers: Mutex::new(answers.into()),
                reads: Mutex::new(Vec::new()),
            }
        }

        async fn reads(&self) -> Vec<String> {
            self.reads.lock().await.clone()
        }
    }

    #[async_trait]
    impl Door for FakeDoor {
        async fn read(&self, url: &str, _session: &Session) -> Result<Document, DoorError> {
            self.reads.lock().await.push(url.to_owned());

            let Some((status, html)) = self.answers.lock().await.pop_front() else {
                return Err(DoorError::Challenged {
                    url: url.to_owned(),
                });
            };

            Ok(Document::new(url.to_owned(), status, html))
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
        let wall = "<html><body><h1>Pardon Our Interruption</h1></body></html>".to_owned();
        let door = Arc::new(FakeDoor::new(vec![(200, wall), (200, search_page())]));
        let site = DubizzleSite::with_ports(config(), door.clone(), Arc::new(FakeFiles::new()));

        let found = site.search(&sofas(), 1).await.unwrap();

        let listings = found
            .listings()
            .iter()
            .map(|listing| (listing.title(), listing.price()))
            .collect::<Vec<_>>();

        assert_eq!(listings, [("Grey corner sofa", Some(Aed::new(900)))]);
        assert!(found.is_last());
        assert_eq!(
            door.reads().await,
            [
                "https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc",
                "https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc"
            ]
        );
    }

    #[tokio::test]
    async fn a_wall_that_does_not_clear_leaves_the_page_unread() {
        let wall = "<html><body><h1>Pardon Our Interruption</h1></body></html>".to_owned();
        let door = Arc::new(FakeDoor::new(vec![(200, wall.clone()), (200, wall)]));
        let site = DubizzleSite::with_ports(config(), door, Arc::new(FakeFiles::new()));

        let error = PortError::from(site.search(&sofas(), 1).await.unwrap_err());

        assert_eq!(
            error,
            PortError::Unread {
                reason: "dubizzle.com challenged \
                         https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc, \
                         and nothing cleared it"
                    .to_owned()
            }
        );
    }

    #[tokio::test]
    async fn a_block_is_not_asked_again_and_slows_the_reads_after_it() {
        let block = "<html><body>Request unsuccessful. Incapsula incident ID: 526000560413522183</body></html>";
        let door = Arc::new(FakeDoor::new(vec![(403, block.to_owned())]));
        let site = DubizzleSite::with_ports(config(), door.clone(), Arc::new(FakeFiles::new()));

        let error = site.search(&sofas(), 1).await.unwrap_err();

        assert_eq!(
            error.to_string(),
            "dubizzle.com blocked https://uae.dubizzle.com/classified/search/?keywords=corner+sofa&sorting=date_desc"
        );
        assert_eq!(door.reads().await.len(), 1);
        assert_eq!(site.limiter.pause().await, Duration::from_millis(1));
    }

    #[tokio::test]
    async fn a_listing_dubizzle_has_no_page_for_is_gone_at_once() {
        let missing = "<html><body>Page not found</body></html>".to_owned();
        let door = Arc::new(FakeDoor::new(vec![(404, missing)]));
        let site = DubizzleSite::with_ports(config(), door.clone(), Arc::new(FakeFiles::new()));
        let sofa = Listing::new(
            ListingId::new("101"),
            "Grey corner sofa",
            Some(Aed::new(900)),
            "https://uae.dubizzle.com/classified/101/",
        );

        let page = site.listing(&sofa).await.unwrap();

        assert_eq!(page, None);
        assert_eq!(
            door.reads().await,
            ["https://uae.dubizzle.com/classified/101/"]
        );
    }

    #[tokio::test]
    async fn a_photo_comes_through_the_files_port() {
        let files = Arc::new(FakeFiles::new());
        let site =
            DubizzleSite::with_ports(config(), Arc::new(FakeDoor::new(Vec::new())), files.clone());

        let photo = site.photo("https://dbz-images.dubizzle.com/1.jpg").await.unwrap();

        assert_eq!(photo, Photo::new("image/jpeg", b"photo".to_vec()));
        assert_eq!(
            *files.urls.lock().await,
            ["https://dbz-images.dubizzle.com/1.jpg"]
        );
    }

    #[tokio::test]
    #[ignore = "reads dubizzle.com through a browser"]
    async fn the_live_site_reads_a_search_and_its_newest_listing_in_every_section() {
        let site = DubizzleSite::new(Config::default());
        let searches = [
            Search::new(
                Section::Motors,
                "toyota corolla",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::PropertyForRent,
                "studio",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::PropertyForSale,
                "apartment",
                None,
                Some(Emirate::Dubai),
            ),
            Search::new(
                Section::Classifieds,
                "corner sofa",
                None,
                Some(Emirate::Dubai),
            ),
        ];

        let mut photos = Vec::new();

        for search in &searches {
            let found = site.search(search, 1).await.unwrap();
            let newest = found.listings().first().expect("a listing");
            let page = site.listing(newest).await.unwrap().expect("its page");

            assert!(
                found.listings().iter().all(|listing| listing
                    .location()
                    .is_some_and(|place| place.ends_with("Dubai"))),
                "{}",
                search.describe()
            );
            assert!(page.listing().location().is_some(), "{}", search.describe());
            assert!(!page.description().is_empty(), "{}", search.describe());

            photos.extend(page.photos().first().cloned());
        }

        let second = site.search(&searches[0], 2).await.unwrap();
        let photo = site.photo(&photos[0]).await.unwrap();

        assert!(!second.listings().is_empty());
        assert!(!photo.bytes().is_empty());
    }
}
