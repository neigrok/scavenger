use broker_actions::slots::list_findings::WantedFindings;
use broker_domain::order::OrderId;
use broker_domain::schedule::ScheduleId;
use serde::Deserialize;

use crate::wire::{ClientIdIn, IdIn, TextIn};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindingsQueryIn {
    pub order: Option<IdIn>,
    pub series: Option<IdIn>,
    pub finder: Option<ClientIdIn>,
    #[serde(rename = "ref")]
    pub reference: Option<TextIn>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

impl FindingsQueryIn {
    pub fn wanted(self) -> WantedFindings {
        WantedFindings {
            order_id: self.order.map(|order| OrderId::new(order.into_uuid())),
            series: self.series.map(|series| ScheduleId::new(series.into_uuid())),
            finder: self.finder.map(ClientIdIn::into_client_id),
            reference: self.reference.map(TextIn::into_string),
        }
    }
}
