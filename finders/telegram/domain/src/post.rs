use std::fmt;

use time::OffsetDateTime;

use crate::chat::ChatId;

// a message's number within its chat, as Telegram counts them: later posts have higher numbers
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PostNumber(i32);

impl PostNumber {
    pub fn new(number: i32) -> Self {
        Self(number)
    }

    pub fn value(self) -> i32 {
        self.0
    }
}

impl fmt::Display for PostNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PostId {
    chat: ChatId,
    number: PostNumber,
}

impl PostId {
    pub fn new(chat: ChatId, number: PostNumber) -> Self {
        Self { chat, number }
    }

    pub fn chat(&self) -> ChatId {
        self.chat
    }

    pub fn number(&self) -> PostNumber {
        self.number
    }
}

// the photos of one album arrive as posts of their own, sharing it; the text rides on one of them
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AlbumId(i64);

impl AlbumId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    id: i64,
    name: Option<String>,
}

impl Sender {
    pub fn new(id: i64, name: Option<String>) -> Self {
        Self { id, name }
    }

    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Photo,
    Video,
    Document,
    Other,
}

impl MediaKind {
    pub fn all() -> [MediaKind; 4] {
        [
            MediaKind::Photo,
            MediaKind::Video,
            MediaKind::Document,
            MediaKind::Other,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            MediaKind::Photo => "photo",
            MediaKind::Video => "video",
            MediaKind::Document => "document",
            MediaKind::Other => "other",
        }
    }

    pub fn named(name: &str) -> Option<MediaKind> {
        MediaKind::all().into_iter().find(|kind| kind.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    id: PostId,
    posted_at: OffsetDateTime,
    sender: Option<Sender>,
    text: String,
    reply_to: Option<PostNumber>,
    forwarded_from: Option<String>,
    edited_at: Option<OffsetDateTime>,
    media: Option<MediaKind>,
    album: Option<AlbumId>,
    deleted_at: Option<OffsetDateTime>,
}

impl Post {
    pub fn new(id: PostId, posted_at: OffsetDateTime, sender: Option<Sender>, text: &str) -> Self {
        Self {
            id,
            posted_at,
            sender,
            text: text.to_owned(),
            reply_to: None,
            forwarded_from: None,
            edited_at: None,
            media: None,
            album: None,
            deleted_at: None,
        }
    }

    pub fn with_reply_to(self, reply_to: PostNumber) -> Self {
        Self {
            reply_to: Some(reply_to),
            ..self
        }
    }

    pub fn with_forwarded_from(self, forwarded_from: &str) -> Self {
        Self {
            forwarded_from: Some(forwarded_from.to_owned()),
            ..self
        }
    }

    pub fn with_edited_at(self, edited_at: OffsetDateTime) -> Self {
        Self {
            edited_at: Some(edited_at),
            ..self
        }
    }

    pub fn with_media(self, media: MediaKind) -> Self {
        Self {
            media: Some(media),
            ..self
        }
    }

    pub fn with_album(self, album: AlbumId) -> Self {
        Self {
            album: Some(album),
            ..self
        }
    }

    pub fn with_deleted_at(self, deleted_at: OffsetDateTime) -> Self {
        Self {
            deleted_at: Some(deleted_at),
            ..self
        }
    }

    pub fn id(&self) -> PostId {
        self.id
    }

    pub fn posted_at(&self) -> OffsetDateTime {
        self.posted_at
    }

    pub fn sender(&self) -> Option<&Sender> {
        self.sender.as_ref()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn reply_to(&self) -> Option<PostNumber> {
        self.reply_to
    }

    pub fn forwarded_from(&self) -> Option<&str> {
        self.forwarded_from.as_deref()
    }

    pub fn edited_at(&self) -> Option<OffsetDateTime> {
        self.edited_at
    }

    pub fn media(&self) -> Option<MediaKind> {
        self.media
    }

    pub fn album(&self) -> Option<AlbumId> {
        self.album
    }

    pub fn deleted_at(&self) -> Option<OffsetDateTime> {
        self.deleted_at
    }

    // when the post's text was last set: an edit makes it a new revision, to be read again
    pub fn revision(&self) -> OffsetDateTime {
        self.edited_at.unwrap_or(self.posted_at)
    }

    pub fn has_photo(&self) -> bool {
        self.media == Some(MediaKind::Photo)
    }

    // a post can be read for what it sells while it stands and says something, within the horizon
    pub fn readable_since(&self, since: OffsetDateTime) -> bool {
        self.deleted_at.is_none() && !self.text.trim().is_empty() && self.posted_at >= since
    }
}

// what Telegram says happened in a watched chat, as it happens
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Posted(Post),
    Edited(Post),
    Deleted {
        chat: ChatId,
        numbers: Vec<PostNumber>,
    },
}

// the posts written since the newest one mirrored, read newest first a page at a time
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    newest: Option<PostNumber>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    posts: Vec<Post>,
    closed: bool,
}

impl Filled {
    pub fn posts(&self) -> &[Post] {
        &self.posts
    }

    pub fn into_posts(self) -> Vec<Post> {
        self.posts
    }

    // the page reached the newest mirrored post, or the chat's beginning: no page after it is needed
    pub fn closed(&self) -> bool {
        self.closed
    }
}

impl Gap {
    pub fn new(newest: Option<PostNumber>) -> Self {
        Self { newest }
    }

    pub fn fill(&self, page: Vec<Post>) -> Filled {
        // an empty mirror takes the newest page only: the walk back brings the rest
        let Some(newest) = self.newest else {
            return Filled {
                posts: page,
                closed: true,
            };
        };

        let reached = page.is_empty() || page.iter().any(|post| post.id().number() <= newest);
        let posts = page.into_iter().filter(|post| post.id().number() > newest).collect();

        Filled {
            posts,
            closed: reached,
        }
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn post(number: i32) -> Post {
        Post::new(
            PostId::new(ChatId::new(1), PostNumber::new(number)),
            datetime!(2026-12-13 10:00 UTC),
            None,
            "Big sofa, 500 AED",
        )
    }

    fn numbers(filled: &Filled) -> Vec<i32> {
        filled.posts().iter().map(|post| post.id().number().value()).collect()
    }

    #[test]
    fn a_gap_takes_what_is_newer_than_the_mirror_and_closes_where_the_mirror_begins() {
        let gap = Gap::new(Some(PostNumber::new(20)));

        let open = gap.fill(vec![post(40), post(39), post(38)]);
        let reached = gap.fill(vec![post(22), post(21), post(20), post(19)]);

        assert_eq!(numbers(&open), [40, 39, 38]);
        assert!(!open.closed());
        assert_eq!(numbers(&reached), [22, 21]);
        assert!(reached.closed());
    }

    #[test]
    fn an_empty_mirror_takes_only_the_newest_page() {
        let filled = Gap::new(None).fill(vec![post(40), post(39)]);

        assert_eq!(numbers(&filled), [40, 39]);
        assert!(filled.closed());
    }

    #[test]
    fn only_a_standing_post_with_text_within_the_horizon_is_read() {
        let since = datetime!(2026-12-01 0:00 UTC);

        assert!(post(1).readable_since(since));
        assert!(!post(1).readable_since(datetime!(2026-12-14 0:00 UTC)));
        assert!(!post(1).with_deleted_at(datetime!(2026-12-13 11:00 UTC)).readable_since(since));
        assert!(!Post::new(post(1).id(), post(1).posted_at(), None, "  ").readable_since(since));
    }
}
