use counterparty::placing::findings::Finding;
use counterparty::placing::ids::Seq;
use counterparty::placing::log::{Cursor, EventKind};
use counterparty::placing::orders::Answer;
use counterparty::placing::port::{Broker, BrokerError};
use shopper_domain::candidate::{Find, FindingPlace, ItemId};
use shopper_domain::fact::Fact;
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::step::StepId;
use time::OffsetDateTime;
use tracing::warn;

use crate::errands::take_fact::TakeFact;
use crate::findings::Findings;
use crate::repositories::{
    Batches, CursorRepository, ErrandRepository, StepRepository, StoreError,
};

#[derive(Debug, thiserror::Error)]
pub enum FollowLogError {
    #[error(transparent)]
    Broker(#[from] BrokerError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    // how many of the events were facts of the shopper's errands
    Read { facts: usize },
    // the broker has another log, so a new database: the orders of open errands are gone with the old one, and the
    // errands end by themselves once they have waited long enough
    AnotherLog,
}

// what an event tells of an order
enum News {
    Fact(Fact),
    // what it says is in its file
    Reported(Finding),
    Researched(Finding),
}

// reads the next page of the broker's log, waiting there for one, and tells each errand what happened to its orders
pub struct FollowLog<'a> {
    broker: &'a dyn Broker,
    cursor: &'a dyn CursorRepository,
    steps: &'a dyn StepRepository,
    take_fact: TakeFact<'a>,
}

impl<'a> FollowLog<'a> {
    // how many events are read at once
    const PAGE: usize = 500;

    pub fn new(
        broker: &'a dyn Broker,
        cursor: &'a dyn CursorRepository,
        steps: &'a dyn StepRepository,
        errands: &'a dyn ErrandRepository,
        batches: &'a dyn Batches,
    ) -> Self {
        Self {
            broker,
            cursor,
            steps,
            take_fact: TakeFact::new(errands, batches),
        }
    }

    pub async fn run(&self, now: OffsetDateTime) -> Result<Followed, FollowLogError> {
        // nothing that happened before the shopper first follows the log is about an errand of its own
        let cursor = match self.cursor.find().await? {
            Some(cursor) => cursor,
            None => self.broker.log_end().await?,
        };

        let page = match self.broker.events(&cursor, Self::PAGE).await {
            Ok(page) => page,
            Err(BrokerError::CursorUnknown { log_id, .. }) => {
                self.cursor.put(&Cursor::new(Seq::new(0), log_id)).await?;

                return Ok(Followed::AnotherLog);
            }
            Err(error) => return Err(error.into()),
        };

        let (events, cursor) = page.into_parts();
        let mut facts = 0;
        for event in &events {
            let kind = match event.kind() {
                Ok(kind) => kind,
                Err(unreadable) => {
                    warn!(
                        seq = event.seq().value(),
                        event = unreadable.name(),
                        reason = unreadable.reason(),
                        "the shopper passed over an event it can't read"
                    );
                    continue;
                }
            };
            let Some((order, news)) = Self::news(event.seq(), kind) else {
                continue;
            };
            // an order no step of the shopper asked for is someone else's
            let Some(step) = self.steps.find(StepId::asking(order)).await? else {
                continue;
            };

            let fact = match news {
                News::Fact(fact) => fact,
                News::Reported(finding) => {
                    match Findings::new(self.broker).report(&finding).await? {
                        Some(report) => Fact::Reported { order, report },
                        None => continue,
                    }
                }
                News::Researched(finding) => {
                    match Findings::new(self.broker).research(&finding).await? {
                        Some(conclusion) => Fact::Researched { order, conclusion },
                        None => continue,
                    }
                }
            };

            self.take_fact.run(step.errand(), &fact, now).await?;
            facts += 1;
        }

        // the cursor moves last: a page cut off halfway is read again, and what it told before changes nothing
        self.cursor.put(&cursor).await?;

        Ok(Followed::Read { facts })
    }

    // what an event says of an order, in the errands' words
    fn news(seq: Seq, kind: &EventKind) -> Option<(OrderId, News)> {
        match kind {
            EventKind::OfferAnswered {
                order,
                counterparty,
                answer,
                reason,
            } => {
                let order = OrderId::new(order.uuid());
                let counterparty = CounterpartyId::new(counterparty.as_str());
                let fact = match answer {
                    Answer::Yes => Fact::SourceLooking {
                        order,
                        counterparty,
                    },
                    Answer::No => Fact::SourceRefused {
                        order,
                        counterparty,
                        reason: reason.clone().unwrap_or_default(),
                    },
                };

                Some((order, News::Fact(fact)))
            }
            EventKind::OfferLooked {
                order,
                counterparty,
                missed,
            } => {
                let order = OrderId::new(order.uuid());
                let counterparty = CounterpartyId::new(counterparty.as_str());
                let fact = match missed {
                    None => Fact::SourceDone {
                        order,
                        counterparty,
                    },
                    Some(missed) => Fact::SourceFailing {
                        order,
                        counterparty,
                        reason: missed.clone(),
                    },
                };

                Some((order, News::Fact(fact)))
            }
            EventKind::FindingPosted(posted) => {
                let finding = posted.finding(seq);
                let envelope = finding.envelope();
                let order = OrderId::new(finding.order_id().uuid());

                if Findings::is_report(&finding) {
                    return Some((order, News::Reported(finding)));
                }
                if Findings::is_research(&finding) {
                    return Some((order, News::Researched(finding)));
                }

                let counterparty = CounterpartyId::new(finding.holder().as_str());
                let place = FindingPlace::new(order, finding.n());
                if Findings::is_market(&finding) {
                    let told = Fact::MarketTold {
                        counterparty,
                        title: envelope.title().to_owned(),
                        place,
                        told_at: envelope.observed_at(),
                    };

                    return Some((order, News::Fact(told)));
                }

                let item = ItemId::found(&counterparty, envelope.reference(), place);
                let find = Find::new(
                    item,
                    counterparty,
                    place,
                    envelope.title(),
                    envelope.web_url(),
                );

                Some((order, News::Fact(Fact::Found(find))))
            }
            EventKind::OrderEnded { order, .. } => {
                let order = OrderId::new(order.uuid());

                Some((order, News::Fact(Fact::OrderEnded(order))))
            }
            EventKind::CounterpartyRegistered(_)
            | EventKind::CounterpartyUnregistered(_)
            | EventKind::OrderPublished { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::SlotReleased { .. }
            | EventKind::ScheduleChanged { .. } => None,
        }
    }
}
