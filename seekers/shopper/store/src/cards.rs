use async_trait::async_trait;
use shopper_actions::repositories::{CardRepository, StoreError};
use shopper_domain::card::{Card, CardFace};
use shopper_domain::message::MessageNumber;
use shopper_domain::people::TelegramId;
use shopper_domain::request::RequestId;
use shopper_domain::sighting::ItemId;
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct CardStore {
    pool: SqlitePool,
}

impl CardStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct CardRow {
    person: i64,
    number: i64,
    request: String,
    item: String,
    title: String,
    reason: String,
    change: Option<String>,
    url: Option<String>,
}

impl TryFrom<CardRow> for Card {
    type Error = StoreError;

    fn try_from(row: CardRow) -> Result<Self, StoreError> {
        let uuid = |id: &str| {
            Uuid::parse_str(id).map_err(|error| {
                StoreError::new(
                    "read a card",
                    &format!(
                        "card {} names \"{id}\", which is no uuid: {error}",
                        row.number
                    ),
                )
            })
        };

        Ok(Card::new(
            TelegramId::new(row.person),
            MessageNumber::new(row.number),
            RequestId::new(uuid(&row.request)?),
            ItemId::new(uuid(&row.item)?),
            CardFace::new(
                &row.title,
                &row.reason,
                row.change.as_deref(),
                row.url.as_deref(),
            ),
        ))
    }
}

#[async_trait]
impl CardRepository for CardStore {
    async fn add(&self, card: &Card) -> Result<(), StoreError> {
        let face = card.face();

        sqlx::query(
            "INSERT INTO cards (person, number, request, item, title, reason, change, url) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(card.person().value())
        .bind(card.number().value())
        .bind(card.request().to_string())
        .bind(card.item().to_string())
        .bind(face.title())
        .bind(face.reason())
        .bind(face.change())
        .bind(face.url())
        .execute(&self.pool)
        .await
        .map_err(|error| StoreError::new("keep a card", &error.to_string()))?;

        Ok(())
    }

    async fn find(
        &self,
        person: TelegramId,
        number: MessageNumber,
    ) -> Result<Option<Card>, StoreError> {
        let row =
            sqlx::query_as::<_, CardRow>("SELECT * FROM cards WHERE person = ? AND number = ?")
                .bind(person.value())
                .bind(number.value())
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| StoreError::new("find a card", &error.to_string()))?;

        row.map(Card::try_from).transpose()
    }

    async fn recent(&self, person: TelegramId, most: usize) -> Result<Vec<Card>, StoreError> {
        let rows = sqlx::query_as::<_, CardRow>(
            "SELECT * FROM (SELECT * FROM cards WHERE person = ? ORDER BY number DESC LIMIT ?) \
             ORDER BY number",
        )
        .bind(person.value())
        .bind(most as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| StoreError::new("read a person's recent cards", &error.to_string()))?;

        rows.into_iter().map(Card::try_from).collect()
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::request::TurnId;

    use super::*;
    use crate::Database;

    #[tokio::test]
    async fn a_card_is_found_by_its_persons_chat_and_number_and_read_back_newest_last() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shopper.db");
        let database = Database::open(&path, TelegramId::new(111)).await.unwrap();
        let cards = database.cards();

        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let request = TurnId::new(TelegramId::new(111), john, MessageNumber::new(8)).request(1);
        let card = |person, number, face| {
            let item = ItemId::referenced("big-shop", "sofa-1");
            Card::new(person, MessageNumber::new(number), request, item, face)
        };
        let plain = CardFace::new("Grey sofa", "Grey, as you asked", None, None);
        let cheaper = CardFace::new(
            "Grey sofa",
            "Still grey",
            Some("Down to 400 AED"),
            Some("https://shop.test/sofa-1"),
        );

        let first = card(john, 9, plain.clone());
        let second = card(john, 12, cheaper);
        let third = card(john, 15, plain.clone());
        for card in [&third, &first, &second, &card(jane, 12, plain)] {
            cards.add(card).await.unwrap();
        }

        assert_eq!(
            cards.find(john, MessageNumber::new(12)).await.unwrap(),
            Some(second.clone())
        );
        assert_eq!(cards.find(jane, MessageNumber::new(9)).await.unwrap(), None);
        assert_eq!(cards.recent(john, 2).await.unwrap(), [second, third]);
    }
}
