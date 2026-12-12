use broker_domain::client::ClientId;
use broker_domain::order::{Answer, AnswerError, Offer, OrderId, Reason};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct AnswerOffer<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum AnswerOfferError {
    #[error("no order {}", .0.value())]
    NotFound(OrderId),
    #[error(transparent)]
    Answer(#[from] AnswerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> AnswerOffer<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        finder: &ClientId,
        order_id: OrderId,
        answer: Answer,
        reason: Option<Reason>,
    ) -> Result<AsOf<Offer>, AnswerOfferError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let Some(order) = turn.orders().find(order_id).await? else {
            return Err(AnswerOfferError::NotFound(order_id));
        };
        let answered = order.answer(finder, answer, reason, now)?;

        let (order, batch) = answered.into_parts();
        let events_seq = turn.commit(batch).await?;

        let Some(offer) = order.offer(finder) else {
            unreachable!("an order answered by {} holds its offer", finder.as_str());
        };
        Ok(AsOf::new(offer.clone(), events_seq, now))
    }
}
