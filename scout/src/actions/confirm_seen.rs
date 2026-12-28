use crate::domain::batch::{Batch, Write};
use crate::domain::numbers::Cursor;
use crate::error::Error;
use crate::store::batches::CommitError;
use crate::store::database::Database;

// remembers that what was told up to a cursor was read. Said twice, it changes nothing the second time
pub struct ConfirmSeen<'a> {
    database: &'a Database,
}

impl<'a> ConfirmSeen<'a> {
    pub fn new(database: &'a Database) -> Self {
        Self { database }
    }

    pub async fn run(&self, cursor: Cursor) -> Result<usize, Error> {
        let items = self.database.items();

        if let Some(order) = cursor.order()
            && self.database.orders().find(order).await?.is_none()
        {
            return Err(Error::UnknownOrder(order));
        }
        let newest = items.last_telling().await?;
        if cursor.through() > newest {
            return Err(Error::CursorAhead { cursor, newest });
        }

        loop {
            let unseen = items.unseen(cursor.order()).await?;

            let mut batch = Batch::new();
            for item in unseen {
                let seen = item.clone().seen_through(cursor.through());

                if seen != item {
                    batch.write(Write::ChangedItem(seen));
                }
            }

            match self.database.batches().commit(&batch).await {
                Ok(()) => return Ok(batch.writes().len()),
                Err(CommitError::Outdated) => continue,
                Err(CommitError::Store(error)) => return Err(Error::Store(error)),
            }
        }
    }
}
