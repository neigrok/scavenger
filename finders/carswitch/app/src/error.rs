use carswitch_actions::deliveries::DeliverError;
use carswitch_actions::orders::AnswerOrderError;
use carswitch_actions::site::SiteError;
use carswitch_store::StoreError;
use finder::broker::BrokerError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Site(#[from] SiteError),
    #[error(transparent)]
    Answer(#[from] AnswerOrderError),
    #[error(transparent)]
    Deliver(#[from] DeliverError),
}
