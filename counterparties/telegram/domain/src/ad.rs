use std::collections::BTreeMap;

use time::OffsetDateTime;

use crate::category::Category;
use crate::money::Price;
use crate::post::{Post, PostId};
use crate::reading::AdReading;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdKind {
    // sells or gives away something
    Sale,
    // looks for something to buy
    Wanted,
    // a service, a rental, a question, talk
    Other,
}

impl AdKind {
    pub fn all() -> [AdKind; 3] {
        [AdKind::Sale, AdKind::Wanted, AdKind::Other]
    }

    pub fn name(self) -> &'static str {
        match self {
            AdKind::Sale => "sale",
            AdKind::Wanted => "wanted",
            AdKind::Other => "other",
        }
    }

    pub fn named(name: &str) -> Option<AdKind> {
        AdKind::all().into_iter().find(|kind| kind.name() == name)
    }
}

// one thing a post offers, in English whatever language the post is in
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    title: String,
    category: Category,
    words: Vec<String>,
    price: Option<Price>,
}

impl Item {
    pub fn new(title: &str, category: Category, words: Vec<String>, price: Option<Price>) -> Self {
        Self {
            title: title.to_owned(),
            category,
            words,
            price,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn category(&self) -> Category {
        self.category
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }

    pub fn price(&self) -> Option<&Price> {
        self.price.as_ref()
    }
}

// a post as read for what it offers: one revision of its text, its kind and its items
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ad {
    post: PostId,
    posted_at: OffsetDateTime,
    revision: OffsetDateTime,
    kind: AdKind,
    items: Vec<Item>,
    record: String,
}

impl Ad {
    pub fn new(post: &Post, reading: AdReading) -> Self {
        Self {
            post: post.id(),
            posted_at: post.posted_at(),
            revision: post.revision(),
            kind: reading.kind(),
            items: reading.items().to_vec(),
            record: reading.record().to_owned(),
        }
    }

    // an ad as it was kept, read back
    pub fn kept(reading: AdReading, posted_at: OffsetDateTime, revision: OffsetDateTime) -> Self {
        Self {
            post: reading.post(),
            posted_at,
            revision,
            kind: reading.kind(),
            items: reading.items().to_vec(),
            record: reading.record().to_owned(),
        }
    }

    pub fn post(&self) -> PostId {
        self.post
    }

    pub fn posted_at(&self) -> OffsetDateTime {
        self.posted_at
    }

    pub fn revision(&self) -> OffsetDateTime {
        self.revision
    }

    pub fn kind(&self) -> AdKind {
        self.kind
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    // the reading as the reader wrote it, delivered with the post
    pub fn record(&self) -> &str {
        &self.record
    }
}

// which revision of each post has been read
pub struct Readings {
    revisions: BTreeMap<PostId, OffsetDateTime>,
}

impl Readings {
    pub fn new(ads: &[Ad]) -> Self {
        Self {
            revisions: ads.iter().map(|ad| (ad.post(), ad.revision())).collect(),
        }
    }

    pub fn lack(&self, post: &Post) -> bool {
        self.revisions.get(&post.id()) != Some(&post.revision())
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;
    use crate::chat::ChatId;
    use crate::post::PostNumber;

    fn post(number: i32) -> Post {
        Post::new(
            PostId::new(ChatId::new(1), PostNumber::new(number)),
            datetime!(2026-12-13 10:00 UTC),
            None,
            "Big sofa, 500 AED",
        )
    }

    #[test]
    fn an_edited_post_is_read_again() {
        let read = post(20);
        let edited = post(20).with_edited_at(datetime!(2026-12-13 12:00 UTC));
        let reading = AdReading::new(read.id(), AdKind::Other, Vec::new(), "{}");
        let readings = Readings::new(&[Ad::new(&read, reading)]);

        assert!(!readings.lack(&read));
        assert!(readings.lack(&edited));
        assert!(readings.lack(&post(21)));
    }
}
