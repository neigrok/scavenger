use counterparty::taking::broker::{BrokerError, Envelope, File, SlotNumber};
use counterparty::taking::courier::{self, Courier, Parcel};
use counterparty::taking::photos::{Photo, Photos};
use order_content::offer::{OfferPrice, OfferSheet};
use telegram_domain::delivery::Delivery;

use crate::repositories::{ChatRepository, PostRepository, StoreError};
use crate::telegram::{Telegram, TelegramError};

#[derive(Debug, thiserror::Error)]
pub enum DeliverPostError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    Sent(SlotNumber),
    // the order already holds it
    Held,
    // the post was deleted
    Moot,
}

impl From<courier::Delivered> for Delivered {
    fn from(delivered: courier::Delivered) -> Self {
        match delivered {
            courier::Delivered::Sent(slot) => Delivered::Sent(slot),
            courier::Delivered::Held => Delivered::Held,
        }
    }
}

// hands a post to an order as it was written: its text, the price it asks, and its album's photos, fetched from Telegram
pub struct DeliverPost<'a> {
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> DeliverPost<'a> {
    pub fn new(
        telegram: &'a dyn Telegram,
        posts: &'a dyn PostRepository,
        chats: &'a dyn ChatRepository,
    ) -> Self {
        Self {
            telegram,
            posts,
            chats,
        }
    }

    pub async fn run(
        &self,
        delivery: &Delivery,
        courier: &Courier<'_>,
    ) -> Result<Delivered, DeliverPostError> {
        if courier.holds(delivery.key()) {
            return Ok(Delivered::Held);
        }

        let Some(post) = self.posts.find(delivery.post()).await? else {
            return Ok(Delivered::Moot);
        };

        let Some(chat) = self.chats.find(post.id().chat()).await? else {
            return Ok(Delivered::Moot);
        };

        if post.deleted_at().is_some() {
            return Ok(Delivered::Moot);
        }

        let album = match post.album() {
            Some(album) => self.posts.album(chat.id(), album).await?,
            None => vec![post.clone()],
        };
        let shown = album
            .iter()
            .filter(|photo| photo.has_photo() && photo.deleted_at().is_none())
            .collect::<Vec<_>>();

        let fingerprint = delivery.fingerprint(post.text(), &shown);
        let repeated = courier.repeat(delivery.key(), &fingerprint, delivery.observed_at()).await?;
        if let Some(repeated) = repeated {
            return Ok(Delivered::from(repeated));
        }

        let numbers = shown.iter().map(|photo| photo.id().number()).collect::<Vec<_>>();
        let photos = self.telegram.photos(&chat, &numbers).await?;

        let message = File::new(
            "message.txt",
            "text/plain; charset=utf-8",
            post.text().as_bytes().to_vec(),
        );
        let envelope = Envelope::new(delivery.observed_at(), delivery.title())
            .with_url(delivery.url())
            .with_reference(delivery.reference());

        let price = delivery
            .price()
            .map(|price| OfferPrice::new(&price.amount().to_string(), price.currency().code()));
        let sheet = OfferSheet::new(price)
            .with_text("posted_on", Some(&delivery.posted_at().date().to_string()));
        let offer = File::new(
            OfferSheet::FILE,
            "application/json",
            sheet.json().into_bytes(),
        );
        let is_whole = photos.len() == shown.len();
        let photos = photos
            .into_iter()
            .map(|photo| Photo::new("image/jpeg", photo.jpeg().to_vec()))
            .collect::<Vec<_>>();
        let parcel = Parcel::new(envelope)
            .with_file(message, "message")
            .with_file(offer, OfferSheet::ROLE)
            .with_photos(&Photos::new(photos));

        // short of a photo, the post is fetched again at the next look
        let parcel = match is_whole {
            true => parcel.with_fingerprint(fingerprint),
            false => parcel,
        };

        Ok(Delivered::from(
            courier.deliver(delivery.key(), &parcel).await?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use counterparty::taking::testing::FakeBroker;
    use telegram_domain::category::Category;
    use telegram_domain::post::{AlbumId, MediaKind};
    use telegram_domain::query::{Phrase, Query};

    use super::*;
    use crate::testing::{
        FakeChats, FakePosts, FakeTelegram, order_id, post, sofa_ad, watched_chat,
    };

    #[tokio::test]
    async fn a_post_goes_with_its_album_s_photos_once() {
        let broker = FakeBroker::new();
        let courier = Courier::assigned(&broker, order_id(1)).await.unwrap();
        let telegram = FakeTelegram::new();
        let posts = FakePosts::new();
        let chats = FakeChats::new();

        chats.put(&watched_chat()).await.unwrap();

        let album = AlbumId::new(7);
        let caption = post(1, 20).with_media(MediaKind::Photo).with_album(album);
        let second_photo = post(1, 21).with_media(MediaKind::Photo).with_album(album);
        posts.put_all(&[caption.clone(), second_photo]).await.unwrap();

        let query = Query::new(
            BTreeSet::from([Category::Furniture]),
            vec![Phrase::new("sofa")],
            None,
        );
        let delivery = query.deliveries(&[sofa_ad(&caption, 500)], &[watched_chat()]).remove(0);

        let action = DeliverPost::new(&telegram, &posts, &chats);

        let first = action.run(&delivery, &courier).await.unwrap();
        let again = action.run(&delivery, &courier).await.unwrap();

        let uploaded = broker
            .uploads
            .lock()
            .await
            .iter()
            .map(|(_, _, file)| file.name().to_owned())
            .collect::<Vec<_>>();
        let envelope = broker.readies.lock().await[0].2.clone();

        assert_eq!(first, Delivered::Sent(SlotNumber::new(1)));
        assert_eq!(again, Delivered::Held);
        assert_eq!(
            uploaded,
            ["message.txt", "offer.json", "photo-1.jpg", "photo-2.jpg"]
        );
        assert_eq!(envelope.title(), "Grey corner sofa, 500 AED");
        assert_eq!(envelope.url(), Some("https://t.me/fleamarket/20"));
        assert_eq!(envelope.reference(), Some("fleamarket/20"));
    }
}
