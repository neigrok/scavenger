use async_trait::async_trait;
use scraper::{Html, Selector};
use serde::Deserialize;
use web::client::Document;

// an AWS WAF wall, as the page it is drawn on holds it: the page it guards, the keys its scripts were drawn with, and
// where its scripts are. The keys change with every page drawn, so a wall is answered as soon as it is read
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wall {
    url: String,
    key: String,
    iv: String,
    context: String,
    challenge_script: String,
    captcha_script: Option<String>,
}

#[derive(Deserialize)]
struct GokuPropsIn {
    key: String,
    iv: String,
    context: String,
}

impl Wall {
    // `window.gokuProps = {"key":…,"iv":…,"context":…}` and the scripts from awswaf.com; a page without them is no wall
    // a solver could answer
    pub fn read(page: &Document) -> Option<Self> {
        let html = page.html();
        let props = &html[html.find("gokuProps")?..];
        let props = &props[props.find('{')?..];
        let props = &props[..=props.find('}')?];
        let props = serde_json::from_str::<GokuPropsIn>(props).ok()?;

        let scripts = Selector::parse("script[src]").ok()?;
        let document = Html::parse_document(html);
        let sources = document
            .select(&scripts)
            .filter_map(|script| script.value().attr("src"))
            .collect::<Vec<_>>();
        let challenge_script = sources.iter().find(|source| source.ends_with("/challenge.js"))?;
        let captcha_script = sources.iter().find(|source| source.ends_with("/captcha.js"));

        Some(Self {
            url: page.url().to_owned(),
            key: props.key,
            iv: props.iv,
            context: props.context,
            challenge_script: (*challenge_script).to_owned(),
            captcha_script: captcha_script.map(|source| (*source).to_owned()),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn iv(&self) -> &str {
        &self.iv
    }

    pub fn context(&self) -> &str {
        &self.context
    }

    pub fn challenge_script(&self) -> &str {
        &self.challenge_script
    }

    pub fn captcha_script(&self) -> Option<&str> {
        self.captcha_script.as_deref()
    }

    // where an answered wall's voucher is traded for the token the site asks for: beside its challenge script
    pub fn voucher_url(&self) -> String {
        let folder = self.challenge_script.rsplit_once('/').map_or("", |(folder, _)| folder);

        format!("{folder}/voucher")
    }

    // the site the wall guards, as its requests name their origin
    pub fn origin(&self) -> &str {
        let after_scheme = self.url.find("://").map_or(0, |at| at + 3);
        let end = self.url[after_scheme..].find('/').map_or(self.url.len(), |at| after_scheme + at);

        &self.url[..end]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    name: String,
    value: String,
}

impl Token {
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SolverError {
    #[error("no solver is configured, so a captcha cannot be answered")]
    Unconfigured,
    #[error("the solver did not answer: {reason}")]
    Unreachable { reason: String },
    #[error("the solver turned the captcha down: {reason}")]
    Declined { reason: String },
    #[error("the solver did not answer within {seconds} s")]
    TimedOut { seconds: u64 },
    #[error("AWS WAF did not trade the solved voucher for a token at {url}: {reason}")]
    Unredeemed { url: String, reason: String },
}

// answers a wall with the token that lets the next request through
#[async_trait]
pub trait Solver: Send + Sync {
    async fn token(&self, wall: &Wall) -> Result<Token, SolverError>;
}

pub struct NoSolver;

#[async_trait]
impl Solver for NoSolver {
    async fn token(&self, _wall: &Wall) -> Result<Token, SolverError> {
        Err(SolverError::Unconfigured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_is_read_off_its_page_and_trades_its_voucher_beside_its_challenge_script() {
        let html = r#"<html><head>
            <script>window.awsWafCookieDomainList = []; window.gokuProps = {"key":"Big key","iv":"Big iv","context":"Big context"};</script>
            <script src="https://a1.ap-south-1.token.awswaf.com/a1/b2/c3/challenge.js"></script>
            <script src="https://a1.ap-south-1.captcha.awswaf.com/a1/b2/c3/captcha.js"></script>
        </head></html>"#;
        let page = Document::new(
            "https://example.com/cars?page=2".to_owned(),
            405,
            html.to_owned(),
        );
        let bare = Document::new(
            "https://example.com/cars".to_owned(),
            405,
            "<html></html>".to_owned(),
        );

        let wall = Wall::read(&page).unwrap();

        assert_eq!(
            wall,
            Wall {
                url: "https://example.com/cars?page=2".to_owned(),
                key: "Big key".to_owned(),
                iv: "Big iv".to_owned(),
                context: "Big context".to_owned(),
                challenge_script: "https://a1.ap-south-1.token.awswaf.com/a1/b2/c3/challenge.js"
                    .to_owned(),
                captcha_script: Some(
                    "https://a1.ap-south-1.captcha.awswaf.com/a1/b2/c3/captcha.js".to_owned()
                ),
            }
        );
        assert_eq!(
            wall.voucher_url(),
            "https://a1.ap-south-1.token.awswaf.com/a1/b2/c3/voucher"
        );
        assert_eq!(wall.origin(), "https://example.com");
        assert_eq!(Wall::read(&bare), None);
    }
}
