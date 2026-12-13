use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, broadcast, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);
pub const START_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum CdpError {
    #[error("no browser at {path}: {reason}")]
    Spawn { path: String, reason: String },
    #[error("the browser did not say where to listen: {reason}")]
    Start { reason: String },
    #[error("the browser's socket could not be reached: {reason}")]
    Connect { reason: String },
    #[error("the browser did not answer {method}: {reason}")]
    Command { method: String, reason: String },
}

pub struct Connection {
    next: AtomicU64,
    sink: Mutex<SplitSink<WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>, Message>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    events: broadcast::Sender<Value>,
    child: Mutex<Child>,
}

impl Connection {
    pub async fn launch(
        executable: &Path,
        headless: bool,
        profile: &Path,
    ) -> Result<Self, CdpError> {
        let mut child = Command::new(executable)
            .args(Self::args(headless, profile))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| CdpError::Spawn {
                path: executable.display().to_string(),
                reason: error.to_string(),
            })?;

        let listening = Self::listening(&mut child).await?;
        let (socket, _) = tokio_tungstenite::connect_async(&listening).await.map_err(|error| {
            CdpError::Connect {
                reason: error.to_string(),
            }
        })?;

        let (sink, stream) = socket.split();
        let (events, _) = broadcast::channel(1024);
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tokio::spawn(Self::listen(stream, Arc::clone(&pending), events.clone()));

        Ok(Self {
            next: AtomicU64::new(0),
            sink: Mutex::new(sink),
            pending,
            events,
            child: Mutex::new(child),
        })
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, CdpError> {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let (answered, answer) = oneshot::channel();

        self.pending.lock().await.insert(id, answered);

        let mut message = json!({ "id": id, "method": method, "params": params });

        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }

        let sent = self.sink.lock().await.send(Message::Text(message.to_string().into())).await;

        if let Err(error) = sent {
            return Err(CdpError::Command {
                method: method.to_owned(),
                reason: error.to_string(),
            });
        }

        let answered =
            tokio::time::timeout(CALL_TIMEOUT, answer).await.map_err(|_| CdpError::Command {
                method: method.to_owned(),
                reason: format!("no answer within {} s", CALL_TIMEOUT.as_secs()),
            })?;

        let answered = answered.map_err(|_| CdpError::Command {
            method: method.to_owned(),
            reason: "the connection closed".to_owned(),
        })?;

        match answered.get("error") {
            Some(error) => Err(CdpError::Command {
                method: method.to_owned(),
                reason: error.to_string(),
            }),
            None => Ok(answered.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    pub fn events(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    pub async fn close(&self) {
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
    }

    fn args(headless: bool, profile: &Path) -> Vec<String> {
        let mut args = vec![
            format!("--user-data-dir={}", profile.display()),
            "--remote-debugging-port=0".to_owned(),
            "--no-sandbox".to_owned(),
            "--disable-setuid-sandbox".to_owned(),
            "--disable-dev-shm-usage".to_owned(),
            "--disable-gpu".to_owned(),
            "--disable-blink-features=AutomationControlled".to_owned(),
            "--disable-extensions".to_owned(),
            "--disable-background-networking".to_owned(),
            "--disable-sync".to_owned(),
            "--no-first-run".to_owned(),
            "--no-default-browser-check".to_owned(),
            "--hide-scrollbars".to_owned(),
            "--mute-audio".to_owned(),
            "--window-size=1280,800".to_owned(),
        ];

        if headless {
            args.push("--headless=new".to_owned());
        }

        args.push("about:blank".to_owned());
        args
    }

    async fn listening(child: &mut Child) -> Result<String, CdpError> {
        let stderr = child.stderr.take().ok_or_else(|| CdpError::Start {
            reason: "the browser writes nothing".to_owned(),
        })?;

        let mut lines = BufReader::new(stderr).lines();

        let reading = async {
            let mut said = String::new();

            while let Ok(Some(line)) = lines.next_line().await {
                if let Some((_, listening)) = line.rsplit_once("DevTools listening on ")
                    && let Some(ws) = listening.split_whitespace().next()
                {
                    return Ok(ws.to_owned());
                }

                said.push_str(&line);
                said.push('\n');
            }

            Err(CdpError::Start { reason: said })
        };

        tokio::time::timeout(START_TIMEOUT, reading).await.map_err(|_| CdpError::Start {
            reason: format!("nothing within {} s", START_TIMEOUT.as_secs()),
        })?
    }

    async fn listen(
        stream: SplitStream<WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>>,
        pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
        events: broadcast::Sender<Value>,
    ) {
        let mut stream = stream;

        while let Some(message) = stream.next().await {
            let Ok(Message::Text(text)) = message else {
                if message.is_err() {
                    break;
                }

                continue;
            };

            let Ok(message) = serde_json::from_str::<Value>(&text) else {
                continue;
            };

            if let Some(id) = message.get("id").and_then(Value::as_u64) {
                if let Some(answered) = pending.lock().await.remove(&id) {
                    let _ = answered.send(message);
                }

                continue;
            }

            let _ = events.send(message);
        }

        pending.lock().await.clear();
    }
}
