use shopper_domain::people::TelegramId;
use shopper_domain::request::{Change, Request, RequestEnded, RequestId};

use crate::repositories::{PutError, RequestRepository, StoreError};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRequestError {
    #[error("this person has no request {0}")]
    Unknown(RequestId),
    #[error(transparent)]
    Ended(#[from] RequestEnded),
    #[error(transparent)]
    Store(#[from] StoreError),
}

// revises, pauses, resumes or ends a person's request; the send loop brings the broker in line
pub struct ChangeRequest<'a> {
    requests: &'a dyn RequestRepository,
}

impl<'a> ChangeRequest<'a> {
    pub fn new(requests: &'a dyn RequestRepository) -> Self {
        Self { requests }
    }

    pub async fn run(
        &self,
        person: TelegramId,
        id: RequestId,
        change: &Change,
    ) -> Result<Request, ChangeRequestError> {
        loop {
            let Some(request) = self.requests.find(person, id).await? else {
                return Err(ChangeRequestError::Unknown(id));
            };
            let changed = request.clone().changed(change)?;
            if changed == request {
                return Ok(request);
            }

            match self.requests.put(&changed).await {
                Ok(()) => return Ok(changed),
                // the send loop marked it taken in between: the change is made again, to the request as it is now
                Err(PutError::Outdated(_)) => {}
                Err(PutError::Store(error)) => return Err(error.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::message::MessageNumber;
    use shopper_domain::request::{Terms, TurnId};

    use super::*;
    use crate::testing::FakeRequests;

    #[tokio::test]
    async fn a_change_is_made_again_to_the_request_as_it_is_now_and_only_to_the_persons_own() {
        let john = TelegramId::new(100);
        let jane = TelegramId::new(200);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let sofa = Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "");
        let requests = FakeRequests::new();
        requests.add(&sofa).await.unwrap();
        requests.take_before_next_put().await;
        let change = ChangeRequest::new(&requests);

        // new notes owe the broker nothing, so the request stays as the send loop took it
        let no_leather = Change::Revise {
            terms: None,
            notes: Some("No leather".to_owned()),
        };
        change.run(john, sofa.id(), &no_leather).await.unwrap();
        let kept = requests.find(john, sofa.id()).await.unwrap().unwrap();

        let janes = change.run(jane, sofa.id(), &Change::End).await;
        let ended = change.run(john, sofa.id(), &Change::End).await.unwrap();
        let revived = change.run(john, sofa.id(), &Change::Resume).await;

        assert_eq!(
            kept,
            sofa.clone().taken().with_version(2).changed(&no_leather).unwrap().with_version(3)
        );
        assert_eq!(ended, kept.changed(&Change::End).unwrap());
        assert_eq!(
            [janes, revived].map(|refused| refused.unwrap_err().to_string()),
            [
                format!("this person has no request {}", sofa.id()),
                format!(
                    "request {} has ended, and an ended request never changes: start a new one",
                    sofa.id()
                ),
            ]
        );
    }
}
