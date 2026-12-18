use crate::ad::{AdKind, Item};
use crate::category::Category;
use crate::money::Price;
use crate::post::PostId;

// what the reader understood one post to offer: a proposal, made into an ad with the post it reads
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdReading {
    post: PostId,
    kind: AdKind,
    items: Vec<Item>,
    record: String,
}

impl AdReading {
    pub fn new(post: PostId, kind: AdKind, items: Vec<Item>, record: &str) -> Self {
        Self {
            post,
            kind,
            items,
            record: record.to_owned(),
        }
    }

    // the reader said nothing of the post: it offers nothing, and is read again only once edited
    pub fn silent(post: PostId) -> Self {
        Self::new(post, AdKind::Other, Vec::new(), "{}")
    }

    pub fn post(&self) -> PostId {
        self.post
    }

    pub fn kind(&self) -> AdKind {
        self.kind
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn record(&self) -> &str {
        &self.record
    }
}

// what the reader understood an order to want, or why the chats can't serve it: never trusted as it stands
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderReading {
    Search {
        categories: Vec<Category>,
        words: Vec<String>,
        max_price: Option<Price>,
        caveats: Vec<String>,
    },
    Unservable {
        reason: String,
    },
}
