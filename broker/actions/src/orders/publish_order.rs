use broker_domain::client::ClientId;
use broker_domain::order::{Order, OrderId, OrderTerms, Placement, Publication, PublishError};

use crate::store::{AsOf, Snapshot, Store, StoreError};
use crate::write_turn::WriteTurn;

pub struct PublishOrder<'a> {
    store: &'a dyn Store,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishOrderError {
    #[error("no order {} to serve", .0.value())]
    UnknownServed(OrderId),
    #[error(transparent)]
    Publish(#[from] PublishError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl<'a> PublishOrder<'a> {
    pub fn new(store: &'a dyn Store) -> Self {
        Self { store }
    }

    pub async fn run(
        &self,
        owner: &ClientId,
        id: OrderId,
        terms: OrderTerms,
        serves: Option<OrderId>,
    ) -> Result<AsOf<Publication>, PublishOrderError> {
        let turn = WriteTurn::begin(self.store).await?;

        let now = turn.now();
        let existing = turn.orders().find(id).await?;
        let placement = match serves {
            None => Placement::OnItsOwn,
            Some(served) => {
                let Some(served) = turn.orders().find(served).await? else {
                    return Err(PublishOrderError::UnknownServed(served));
                };

                Placement::Serving(served)
            }
        };
        let counterparties = turn.counterparties().all().await?;
        let published = Order::publish(
            existing,
            id,
            owner.clone(),
            placement,
            terms,
            &counterparties,
            now,
        )?;

        let (publication, batch) = published.into_parts();
        let events_seq = turn.commit(batch).await?;

        Ok(AsOf::new(publication, events_seq, now))
    }
}
