use async_trait::async_trait;
use shopper_domain::judgment::{Judgment, Opinion};
use shopper_domain::request::Request;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JudgeError {
    // asked again later, it may answer
    #[error("the judge can't be asked: {reason}")]
    Unavailable { reason: String },
    #[error("the judge's answer can't be used: {reason}")]
    Unusable { reason: String },
}

// all the judge is given: a request with what its person made of its items, and one item to read against it
pub struct Case<'a> {
    request: &'a Request,
    examples: Vec<&'a Judgment>,
    fitting: Vec<&'a Judgment>,
    title: &'a str,
    text: &'a str,
    // the item's text when it was judged before, if it read otherwise
    earlier: Option<&'a str>,
}

impl<'a> Case<'a> {
    pub fn new(
        request: &'a Request,
        examples: Vec<&'a Judgment>,
        fitting: Vec<&'a Judgment>,
        title: &'a str,
        text: &'a str,
        earlier: Option<&'a str>,
    ) -> Self {
        Self {
            request,
            examples,
            fitting,
            title,
            text,
            earlier,
        }
    }

    pub fn request(&self) -> &'a Request {
        self.request
    }

    pub fn examples(&self) -> &[&'a Judgment] {
        &self.examples
    }

    pub fn fitting(&self) -> &[&'a Judgment] {
        &self.fitting
    }

    pub fn title(&self) -> &'a str {
        self.title
    }

    pub fn text(&self) -> &'a str {
        self.text
    }

    pub fn earlier(&self) -> Option<&'a str> {
        self.earlier
    }
}

// the one who reads an item against a request
#[async_trait]
pub trait Judge: Send + Sync {
    async fn judge(&self, case: &Case<'_>) -> Result<Opinion, JudgeError>;
}
