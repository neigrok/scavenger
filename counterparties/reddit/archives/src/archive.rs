use std::time::Duration;

use reddit_actions::reddit::RedditError;
use web::limiter::Limiter;

use crate::wire::DataIn;

// an archive of Reddit, free to read and kept by somebody's goodwill: asked at its own pace, for all orders together,
// more slowly while it pushes back, and given up on when it stalls. Its refusal is told in its own words
pub struct Archive {
    name: &'static str,
    base: String,
    agent: ureq::Agent,
    limiter: Limiter<()>,
}

impl Archive {
    pub fn new(
        name: &'static str,
        base: &str,
        patience: Duration,
        at_once: usize,
        interval: Duration,
    ) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(patience))
            .build()
            .new_agent();

        Self {
            name,
            base: base.trim_end_matches('/').to_owned(),
            agent,
            limiter: Limiter::new(at_once, interval),
        }
    }

    // what the archive answers a path with
    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, RedditError> {
        let _turn = self.limiter.turn(()).await;

        let agent = self.agent.clone();
        let url = format!("{}{path}", self.base);
        let query = query
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect::<Vec<_>>();
        let answered = tokio::task::spawn_blocking(move || {
            let mut response = agent
                .get(&url)
                .query_pairs(query.iter().map(|(key, value)| (key.as_str(), value.as_str())))
                .header("User-Agent", "scavenger")
                .call()?;
            let status = response.status().as_u16();
            let body = response.body_mut().read_to_vec()?;

            Ok::<_, ureq::Error>((status, body))
        })
        .await
        .map_err(|error| RedditError::new(&error.to_string()))?;
        let (status, body) = answered
            .map_err(|error| RedditError::new(&format!("{} gave no answer: {error}", self.name)))?;

        match status {
            200 => self.limiter.read(),
            // too many, or too much at once: Arctic Shift says so as a timeout
            422 | 429 => self.limiter.challenged(),
            _ => {}
        }

        if status == 200 {
            return Ok(body);
        }

        let refusal =
            serde_json::from_slice::<DataIn<serde_json::Value>>(&body).ok().and_then(DataIn::error);
        match refusal {
            Some(refusal) => Err(RedditError::new(&format!(
                "{} answered {status}: {refusal}",
                self.name
            ))),
            None => Err(RedditError::new(&format!(
                "{} answered {status}",
                self.name
            ))),
        }
    }
}
