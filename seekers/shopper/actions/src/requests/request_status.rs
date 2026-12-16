use seeker::ids::ScheduleId;
use seeker::orders::OrderRead;
use seeker::port::{Broker, BrokerError};
use shopper_domain::people::TelegramId;
use shopper_domain::request::{Request, RequestId};

use crate::repositories::{RequestRepository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum RequestStatusError {
    #[error("this person has no request {0}")]
    Unknown(RequestId),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
}

// a request, and its latest order as the broker has it with the finders' answers; none until the broker runs it
pub struct Status {
    request: Request,
    order: Option<OrderRead>,
}

impl Status {
    pub fn new(request: Request, order: Option<OrderRead>) -> Self {
        Self { request, order }
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn order(&self) -> Option<&OrderRead> {
        self.order.as_ref()
    }
}

// tells how a person's request is doing
pub struct RequestStatus<'a> {
    requests: &'a dyn RequestRepository,
    broker: &'a dyn Broker,
}

impl<'a> RequestStatus<'a> {
    pub fn new(requests: &'a dyn RequestRepository, broker: &'a dyn Broker) -> Self {
        Self { requests, broker }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: RequestId,
    ) -> Result<Status, RequestStatusError> {
        let Some(request) = self.requests.find(person, id).await? else {
            return Err(RequestStatusError::Unknown(id));
        };

        let schedule = match self.broker.schedule(ScheduleId::new(id.uuid())).await {
            Ok(schedule) => schedule,
            Err(error) if error.is_refused_as("not_found") => {
                return Ok(Status::new(request, None));
            }
            Err(error) => return Err(error.into()),
        };
        let Some(latest) = schedule.value().current_order() else {
            return Ok(Status::new(request, None));
        };
        let order = self.broker.order(latest).await?;

        Ok(Status::new(request, Some(order)))
    }
}
