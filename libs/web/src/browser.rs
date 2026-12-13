use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast};

use crate::cdp::Connection;
use crate::client::Document;
use crate::session::Session;

const SETTLE: Duration = Duration::from_secs(30);

// a page is ready once its document is what the site came for: a challenge's first document is not
pub trait Ready: Send + Sync {
    fn ready(&self, html: &str) -> bool;
}

pub struct Always;

impl Ready for Always {
    fn ready(&self, _html: &str) -> bool {
        true
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DoorError {
    #[error("the browser could not be started: {reason}")]
    Launch { reason: String },
    #[error("the browser could not read {url}: {reason}")]
    Read { url: String, reason: String },
    #[error("the browser reached {url} but the wall did not clear")]
    Challenged { url: String },
}

#[async_trait]
pub trait Door: Send + Sync {
    async fn read(&self, url: &str, session: &Session) -> Result<Document, DoorError>;
}

pub struct Chromium {
    chrome: Option<PathBuf>,
    headless: bool,
    user_agent: String,
    ready: Arc<dyn Ready>,
    profile: Option<PathBuf>,
    running: Mutex<Option<Running>>,
}

struct Running {
    connection: Connection,
    page: String,
}

impl Chromium {
    pub fn new(
        chrome: Option<PathBuf>,
        headless: bool,
        user_agent: String,
        ready: Arc<dyn Ready>,
        profile: Option<PathBuf>,
    ) -> Self {
        Self {
            chrome,
            headless,
            user_agent,
            ready,
            profile,
            running: Mutex::new(None),
        }
    }

    async fn start(&self) -> Result<Running, DoorError> {
        let chrome = self.executable()?;
        let profile = self.profile.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("scavenger-browser-{}", std::process::id()))
        });

        // a lock left by a browser killed earlier keeps a new one from starting
        if self.profile.is_none() {
            let _ = std::fs::remove_dir_all(&profile);
        }

        std::fs::create_dir_all(&profile).map_err(|error| DoorError::Launch {
            reason: format!("a profile at {}: {error}", profile.display()),
        })?;

        for lock in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
            let _ = std::fs::remove_file(profile.join(lock));
        }

        let connection =
            Connection::launch(&chrome, self.headless, &profile).await.map_err(|error| {
                DoorError::Launch {
                    reason: error.to_string(),
                }
            })?;

        let target = connection
            .call("Target.createTarget", json!({ "url": "about:blank" }), None)
            .await
            .map_err(|error| DoorError::Launch {
                reason: error.to_string(),
            })?;

        let target_id = target["targetId"].as_str().ok_or_else(|| DoorError::Launch {
            reason: format!("no target in {target}"),
        })?;

        let attached = connection
            .call(
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
                None,
            )
            .await
            .map_err(|error| DoorError::Launch {
                reason: error.to_string(),
            })?;

        let page = attached["sessionId"]
            .as_str()
            .ok_or_else(|| DoorError::Launch {
                reason: format!("no page in {attached}"),
            })?
            .to_owned();

        for (method, params) in [
            ("Page.enable", json!({})),
            (
                "Emulation.setUserAgentOverride",
                json!({ "userAgent": self.user_agent, "acceptLanguage": "en-US,en;q=0.9" }),
            ),
            ("Network.enable", json!({})),
        ] {
            connection.call(method, params, Some(&page)).await.map_err(|error| {
                DoorError::Launch {
                    reason: error.to_string(),
                }
            })?;
        }

        Ok(Running { connection, page })
    }

    fn executable(&self) -> Result<PathBuf, DoorError> {
        if let Some(chrome) = &self.chrome {
            return Ok(chrome.clone());
        }

        let candidates = [
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/google-chrome",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ];

        candidates
            .iter()
            .map(Path::new)
            .find(|path| path.is_file())
            .map(Path::to_path_buf)
            .ok_or_else(|| DoorError::Launch {
                reason: "no Chromium is configured, and none is where it usually lives".to_owned(),
            })
    }

    async fn settle(
        &self,
        events: &mut broadcast::Receiver<Value>,
        page: &str,
        frame: &str,
        url: &str,
    ) -> Result<(String, i64), DoorError> {
        let deadline = Instant::now() + SETTLE;
        let mut document: Option<(String, i64)> = None;
        let mut wanted: Option<String> = None;

        loop {
            let left = deadline.saturating_duration_since(Instant::now());

            if left.is_zero() {
                break;
            }

            let Ok(event) = tokio::time::timeout(left, events.recv()).await else {
                break;
            };

            let Ok(event) = event else {
                break;
            };

            if event["sessionId"].as_str() != Some(page) {
                continue;
            }

            match event["method"].as_str() {
                Some("Network.responseReceived") => {
                    let params = &event["params"];

                    if params["type"].as_str() != Some("Document")
                        || params["frameId"].as_str() != Some(frame)
                    {
                        continue;
                    }

                    let request = params["requestId"].as_str().unwrap_or_default().to_owned();
                    let status = params["response"]["status"].as_i64().unwrap_or_default();

                    if status == 200 {
                        wanted = Some(request.clone());
                    }

                    document = Some((request, status));
                }
                Some("Network.loadingFinished") => {
                    let finished = event["params"]["requestId"].as_str().unwrap_or_default();

                    if wanted.as_deref() == Some(finished) {
                        return Ok((finished.to_owned(), 200));
                    }
                }
                _ => {}
            }
        }

        document.ok_or_else(|| DoorError::Read {
            url: url.to_owned(),
            reason: "no document came back".to_owned(),
        })
    }

    async fn keep_cookies(&self, running: &Running, url: &str, session: &Session) {
        let kept = running
            .connection
            .call(
                "Network.getCookies",
                json!({ "urls": [url] }),
                Some(&running.page),
            )
            .await;

        let Ok(kept) = kept else {
            return;
        };

        let Some(cookies) = kept["cookies"].as_array() else {
            return;
        };

        for cookie in cookies {
            let name = cookie["name"].as_str().unwrap_or_default();
            let value = cookie["value"].as_str().unwrap_or_default();
            let domain = cookie["domain"].as_str().unwrap_or_default();

            session.set(name, value, domain.trim_start_matches('.'));
        }
    }
}

#[async_trait]
impl Door for Chromium {
    async fn read(&self, url: &str, session: &Session) -> Result<Document, DoorError> {
        let mut running = self.running.lock().await;

        if running.is_none() {
            *running = Some(self.start().await?);
        }

        let Some(running) = running.as_ref() else {
            return Err(DoorError::Launch {
                reason: "the browser did not start".to_owned(),
            });
        };

        for cookie in session.cookies() {
            let set = running
                .connection
                .call(
                    "Network.setCookie",
                    json!({
                        "name": cookie.name(),
                        "value": cookie.value(),
                        "url": url,
                        "domain": cookie.domain(),
                    }),
                    Some(&running.page),
                )
                .await;

            if let Err(error) = set {
                return Err(DoorError::Read {
                    url: url.to_owned(),
                    reason: error.to_string(),
                });
            }
        }

        let mut events = running.connection.events();

        let _ = running.connection.call("Page.bringToFront", json!({}), Some(&running.page)).await;

        let navigating = running
            .connection
            .call("Page.navigate", json!({ "url": url }), Some(&running.page))
            .await;

        let navigating = match navigating {
            Ok(navigating) => navigating,
            Err(error) => {
                return Err(DoorError::Read {
                    url: url.to_owned(),
                    reason: error.to_string(),
                });
            }
        };

        let frame = navigating["frameId"].as_str().unwrap_or_default().to_owned();
        let deadline = Instant::now() + SETTLE;

        loop {
            let left = deadline.saturating_duration_since(Instant::now());

            if left.is_zero() {
                self.keep_cookies(running, url, session).await;

                return Err(DoorError::Challenged {
                    url: url.to_owned(),
                });
            }

            let settled =
                tokio::time::timeout(left, self.settle(&mut events, &running.page, &frame, url))
                    .await;

            let (request, status) = match settled {
                Ok(Ok(settled)) => settled,
                Ok(Err(error)) => return Err(error),
                Err(_) => {
                    self.keep_cookies(running, url, session).await;

                    return Err(DoorError::Challenged {
                        url: url.to_owned(),
                    });
                }
            };

            self.keep_cookies(running, url, session).await;

            if status != 200 {
                return Err(DoorError::Challenged {
                    url: url.to_owned(),
                });
            }

            let body = running
                .connection
                .call(
                    "Network.getResponseBody",
                    json!({ "requestId": request }),
                    Some(&running.page),
                )
                .await
                .map_err(|error| DoorError::Read {
                    url: url.to_owned(),
                    reason: error.to_string(),
                })?;

            let html = match body["base64Encoded"].as_bool() {
                Some(true) => {
                    decode(body["body"].as_str().unwrap_or_default()).map_err(|reason| {
                        DoorError::Read {
                            url: url.to_owned(),
                            reason,
                        }
                    })?
                }
                _ => body["body"].as_str().unwrap_or_default().to_owned(),
            };

            if self.ready.ready(&html) {
                return Ok(Document::new(url.to_owned(), html));
            }
        }
    }
}

fn decode(body: &str) -> Result<String, String> {
    use base64::Engine;

    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|error| error.to_string())?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    struct Marker;

    impl Ready for Marker {
        fn ready(&self, html: &str) -> bool {
            html.contains("READY")
        }
    }

    #[tokio::test]
    #[ignore = "starts a browser"]
    async fn a_page_that_reloads_itself_is_read_once_it_is_ready() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut served = 0;

        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0u8; 1024];
                let read = socket.read(&mut request).await.unwrap_or_default();
                let request = String::from_utf8_lossy(&request[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("/");

                let body = if path.starts_with("/favicon") {
                    String::new()
                } else {
                    let body = match served {
                        0 => "<html><body><script>setTimeout(() => location.reload(), 100)</script></body></html>".to_owned(),
                        _ => "<html><body>READY</body></html>".to_owned(),
                    };

                    served += 1;
                    body
                };

                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );

                let _ = socket.write_all(response.as_bytes()).await;
            }
        });

        let browser = Chromium::new(
            None,
            true,
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/131.0.0.0 Safari/537.36"
                .to_owned(),
            Arc::new(Marker),
            None,
        );
        let session = Session::new("Chrome".to_owned());
        let document = browser.read(&format!("http://{address}/"), &session).await.unwrap();

        assert_eq!(document.html(), "<html><body>READY</body></html>");
    }
}
