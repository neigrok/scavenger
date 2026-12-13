use finder::broker::{Broker, BrokerError, Envelope, File, OrderId, ReservationId, SlotNumber};
use finder::reservations::Reservations;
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
    // the post was deleted, or the order ended
    Moot,
}

// hands a post to an order as it was written: its text and its album's photos, fetched from Telegram
pub struct DeliverPost<'a> {
    broker: &'a dyn Broker,
    reservations: &'a Reservations,
    telegram: &'a dyn Telegram,
    posts: &'a dyn PostRepository,
    chats: &'a dyn ChatRepository,
}

impl<'a> DeliverPost<'a> {
    pub fn new(
        broker: &'a dyn Broker,
        reservations: &'a Reservations,
        telegram: &'a dyn Telegram,
        posts: &'a dyn PostRepository,
        chats: &'a dyn ChatRepository,
    ) -> Self {
        Self {
            broker,
            reservations,
            telegram,
            posts,
            chats,
        }
    }

    pub async fn run(
        &self,
        order: OrderId,
        delivery: &Delivery,
    ) -> Result<Delivered, DeliverPostError> {
        let reservation = ReservationId::new(order, delivery.key());

        if self.reservations.holds(self.broker, order, reservation).await? {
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
        let numbers = album
            .iter()
            .filter(|photo| photo.has_photo() && photo.deleted_at().is_none())
            .map(|photo| photo.id().number())
            .collect::<Vec<_>>();
        let photos = self.telegram.photos(&chat, &numbers).await?;

        let mut files = vec![File::new(
            "message.txt",
            "text/plain; charset=utf-8",
            post.text().as_bytes().to_vec(),
        )];
        let mut envelope = Envelope::new(delivery.observed_at(), delivery.title())
            .with_url(delivery.url())
            .with_reference(delivery.reference())
            .with_role("message.txt", "message");

        for (index, photo) in photos.iter().enumerate() {
            let name = format!("photo-{}.jpg", index + 1);

            files.push(File::new(&name, "image/jpeg", photo.jpeg().to_vec()));
            envelope = envelope.with_role(&name, "photo");
        }

        let slot = match self.broker.reserve(order, reservation).await {
            Ok(slot) => slot,
            Err(error) if error.closed_order() => return Ok(Delivered::Moot),
            Err(error) => return Err(error.into()),
        };

        for file in &files {
            match self.broker.upload(order, slot, file).await {
                Ok(()) => {}
                Err(error) if error.closed_order() => return Ok(Delivered::Moot),
                Err(error) => return Err(error.into()),
            }
        }

        match self.broker.ready(order, slot, &envelope).await {
            Ok(()) => {}
            Err(error) if error.closed_order() => return Ok(Delivered::Moot),
            Err(error) => return Err(error.into()),
        }

        self.reservations.take(order, reservation).await;

        Ok(Delivered::Sent(slot))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use finder::testing::FakeBroker;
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
        let reservations = Reservations::new();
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

        let action = DeliverPost::new(&broker, &reservations, &telegram, &posts, &chats);

        let first = action.run(order_id(1), &delivery).await.unwrap();
        let again = action.run(order_id(1), &delivery).await.unwrap();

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
        assert_eq!(uploaded, ["message.txt", "photo-1.jpg", "photo-2.jpg"]);
        assert_eq!(envelope.title(), "Grey corner sofa, 500 AED");
        assert_eq!(envelope.url(), Some("https://t.me/fleamarket/20"));
        assert_eq!(envelope.reference(), Some("fleamarket/20"));
    }

    #[tokio::test]
    async fn an_ended_order_makes_the_delivery_moot() {
        let broker = FakeBroker::refusing(BrokerError::NotActive { order: order_id(1) });
        let reservations = Reservations::new();
        let telegram = FakeTelegram::new();
        let posts = FakePosts::new();
        let chats = FakeChats::new();

        chats.put(&watched_chat()).await.unwrap();
        posts.put_all(&[post(1, 20)]).await.unwrap();

        let query = Query::new(BTreeSet::from([Category::Furniture]), Vec::new(), None);
        let delivery = query.deliveries(&[sofa_ad(&post(1, 20), 500)], &[watched_chat()]).remove(0);

        let delivered = DeliverPost::new(&broker, &reservations, &telegram, &posts, &chats)
            .run(order_id(1), &delivery)
            .await
            .unwrap();

        assert_eq!(delivered, Delivered::Moot);
    }
}
