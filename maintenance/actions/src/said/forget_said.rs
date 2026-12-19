use maintenance_domain::ids::{ClientId, SaidId};

use crate::repositories::{SaidRepository, StoreError};

// what a client has read is forgotten; forgotten already, it is as good as forgotten
pub struct ForgetSaid<'a> {
    said: &'a dyn SaidRepository,
}

impl<'a> ForgetSaid<'a> {
    pub fn new(said: &'a dyn SaidRepository) -> Self {
        Self { said }
    }

    pub async fn run(&self, client: &ClientId, id: SaidId) -> Result<(), StoreError> {
        self.said.forget(client, id).await
    }
}
