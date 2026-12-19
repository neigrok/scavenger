use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::process::Command;
use tokio::sync::Semaphore;
use youtube_actions::youtube::{YouTube, YouTubeError};
use youtube_domain::transcript::Transcript;
use youtube_domain::video::{Found, Video};

use crate::wire::{CaptionsIn, SearchedIn, VideoIn};

// YouTube through yt-dlp, which knows its pages as they change: it searches, and tells what a video has. A video's
// captions are fetched from the address yt-dlp gives, which needs nothing more
pub struct YtDlp {
    executable: PathBuf,
    // each run is a process of its own, and YouTube minds a crowd: this many at once, for all orders together
    at_once: Semaphore,
    captions: ureq::Agent,
}

impl YtDlp {
    const AT_ONCE: usize = 6;
    // what a search shows, of which the shortlist takes its own
    const RESULTS: usize = 10;
    // a run that takes longer has stalled
    const PATIENCE: Duration = Duration::from_secs(60);

    pub fn new(executable: &Path) -> Self {
        let captions =
            ureq::Agent::config_builder().timeout_global(Some(Self::PATIENCE)).build().new_agent();

        Self {
            executable: executable.to_owned(),
            at_once: Semaphore::new(Self::AT_ONCE),
            captions,
        }
    }

    // what yt-dlp dumps of an address, as JSON: a video's, or a search's as "ytsearch10:big stroller"
    pub async fn dump(&self, address: &str, options: &[&str]) -> Result<Vec<u8>, YouTubeError> {
        let _turn =
            self.at_once.acquire().await.map_err(|error| YouTubeError::new(&error.to_string()))?;

        let mut command = Command::new(&self.executable);
        command
            .args([
                "--ignore-config",
                "--no-cache-dir",
                "--no-warnings",
                "--dump-single-json",
            ])
            .args(options)
            .arg("--")
            .arg(address)
            .stdin(Stdio::null())
            .kill_on_drop(true);

        let ran = tokio::time::timeout(Self::PATIENCE, command.output()).await;
        let output = match ran {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => {
                let executable = self.executable.display();
                return Err(YouTubeError::new(&format!(
                    "{executable} doesn't run: {error}"
                )));
            }
            Err(_) => {
                let seconds = Self::PATIENCE.as_secs();
                return Err(YouTubeError::new(&format!(
                    "{address} took over {seconds} s"
                )));
            }
        };

        if !output.status.success() {
            // yt-dlp says what went wrong on the last line it writes: "ERROR: [youtube] …: Video unavailable"
            let said = String::from_utf8_lossy(&output.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            let reason = last.unwrap_or("yt-dlp failed and said nothing");

            return Err(YouTubeError::new(reason.trim()));
        }

        Ok(output.stdout)
    }
}

#[async_trait]
impl YouTube for YtDlp {
    async fn search(&self, query: &str) -> Result<Vec<Found>, YouTubeError> {
        let address = format!("ytsearch{}:{query}", Self::RESULTS);
        let dumped = self.dump(&address, &["--flat-playlist"]).await?;

        let searched = serde_json::from_slice::<SearchedIn>(&dumped).map_err(|error| {
            YouTubeError::new(&format!("a search for {query} doesn't read: {error}"))
        })?;

        Ok(searched.found())
    }

    async fn watch(&self, found: &Found) -> Result<Option<Video>, YouTubeError> {
        let id = found.id().as_str();
        let dumped = self.dump(&found.id().url(), &["--skip-download"]).await?;
        let video = serde_json::from_slice::<VideoIn>(&dumped)
            .map_err(|error| YouTubeError::new(&format!("video {id} doesn't read: {error}")))?;

        let tracks = video.tracks();
        let Some(track) = tracks.readable() else {
            return Ok(None);
        };

        let agent = self.captions.clone();
        let url = track.url().to_owned();
        let fetched = tokio::task::spawn_blocking(move || {
            let mut response = agent.get(&url).call()?;
            response.body_mut().read_to_vec()
        })
        .await
        .map_err(|error| YouTubeError::new(&error.to_string()))?;
        let fetched = fetched.map_err(|error| {
            let language = track.language();
            YouTubeError::new(&format!(
                "the {language} captions of video {id} can't be fetched: {error}"
            ))
        })?;

        let captions = serde_json::from_slice::<CaptionsIn>(&fetched).map_err(|error| {
            YouTubeError::new(&format!("the captions of video {id} don't read: {error}"))
        })?;
        let transcript = Transcript::new(&captions.captions());
        if transcript.is_empty() {
            return Ok(None);
        }

        Ok(Some(Video::new(
            found.clone(),
            video.uploaded(),
            transcript,
        )))
    }
}
