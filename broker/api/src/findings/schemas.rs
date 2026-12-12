use broker_actions::repositories::FindingFilter;
use serde::Deserialize;

use crate::api_error::{ApiError, ErrorCode};
use crate::orders::schemas::parsed_order_id;
use crate::wire::{ClientIdIn, TextIn};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindingsQueryIn {
    pub order: Option<String>,
    pub finder: Option<ClientIdIn>,
    #[serde(rename = "ref")]
    pub reference: Option<TextIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

impl FindingsQueryIn {
    pub fn filter(self) -> Result<FindingFilter, ApiError> {
        let order_id = match self.order {
            None => None,
            Some(order) => match parsed_order_id(&order) {
                Some(order_id) => Some(order_id),
                None => {
                    return Err(ApiError::new(
                        ErrorCode::BadRequest,
                        format!("order must be a UUID, not {order:?}"),
                    ));
                }
            },
        };

        Ok(FindingFilter {
            order_id,
            finder: self.finder.map(ClientIdIn::into_client_id),
            reference: self.reference.map(TextIn::into_string),
        })
    }
}
