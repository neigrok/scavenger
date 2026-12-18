use grammers_client::media::Media;
use grammers_client::message::Message;
use grammers_client::tl;
use telegram_domain::chat::ChatId;
use telegram_domain::post::{AlbumId, MediaKind, Post, PostId, PostNumber, Sender};
use time::OffsetDateTime;

// a Telegram message as the mirror keeps it: every message, a service one too, so the numbers stay whole
pub struct MirroredMessage<'a> {
    message: &'a Message,
}

impl<'a> MirroredMessage<'a> {
    pub fn new(message: &'a Message) -> Self {
        Self { message }
    }

    pub fn post(&self, chat: ChatId) -> Post {
        let message = self.message;
        let moment = |seconds: i64| {
            OffsetDateTime::from_unix_timestamp(seconds).unwrap_or(OffsetDateTime::UNIX_EPOCH)
        };

        let id = PostId::new(chat, PostNumber::new(message.id()));
        // the account itself has no bare id: its own posts are mirrored without a sender
        let sender = message.sender().and_then(|peer| {
            let id = peer.id().bare_id()?;

            Some(Sender::new(id, peer.name().map(str::to_owned)))
        });

        let mut post = Post::new(
            id,
            moment(message.date().as_second()),
            sender,
            message.text(),
        );

        if let Some(reply_to) = message.reply_to_message_id() {
            post = post.with_reply_to(PostNumber::new(reply_to));
        }

        if let Some(tl::enums::MessageFwdHeader::Header(header)) = message.forward_header()
            && let Some(from) = header.from_name.or(header.post_author)
        {
            post = post.with_forwarded_from(&from);
        }

        if let Some(edited_at) = message.edit_date() {
            post = post.with_edited_at(moment(edited_at.as_second()));
        }

        if let Some(media) = message.media() {
            // a photo sent as a file is a photo all the same
            let kind = match &media {
                Media::Photo(_) => MediaKind::Photo,
                Media::Document(document) => match document.mime_type() {
                    Some(mime) if mime.starts_with("video/") => MediaKind::Video,
                    Some(mime) if mime.starts_with("image/") => MediaKind::Photo,
                    Some(_) | None => MediaKind::Document,
                },
                Media::Sticker(_)
                | Media::Contact(_)
                | Media::Poll(_)
                | Media::Geo(_)
                | Media::Dice(_)
                | Media::Venue(_)
                | Media::GeoLive(_)
                | Media::WebPage(_) => MediaKind::Other,
                #[allow(clippy::wildcard_enum_match_arm)]
                _ => MediaKind::Other,
            };

            post = post.with_media(kind);
        }

        if let Some(album) = message.grouped_id() {
            post = post.with_album(AlbumId::new(album));
        }

        post
    }
}
