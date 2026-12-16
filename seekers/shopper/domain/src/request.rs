use std::fmt;

use uuid::{Uuid, uuid};

use crate::message::MessageNumber;
use crate::people::TelegramId;

// the namespace the shopper's turns are named in
const TURNS: Uuid = uuid!("6f927864-1f04-4c93-9f83-3b2c260a2804");

// one turn of the agent, named by the first message it answers: cut off and taken again, it is the same turn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnId(Uuid);

impl TurnId {
    pub fn new(bot: TelegramId, person: TelegramId, first: MessageNumber) -> Self {
        let name = format!("{bot}/{person}/{}", first.value());

        Self(Uuid::new_v5(&TURNS, name.as_bytes()))
    }

    // the id of the n-th request the turn starts, the same however often the turn is taken
    pub fn request(self, nth: u32) -> RequestId {
        RequestId(Uuid::new_v5(&self.0, format!("start/{nth}").as_bytes()))
    }
}

// a request's id, which is its schedule's at the broker too
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(Uuid);

impl RequestId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// what finders look for, as an order's content in JSON: the agent writes it and finders read it, the shopper never
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms(String);

impl Terms {
    pub fn new(json: &str) -> Self {
        Self(json.to_owned())
    }

    pub fn json(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestState {
    Searching,
    Paused,
    Ended,
}

// where a request's latest change is: the broker is owed it until it takes it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatestChange {
    Owed,
    Taken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Revise {
        terms: Option<Terms>,
        notes: Option<String>,
    },
    Pause,
    Resume,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("request {id} has ended, and an ended request never changes: start a new one")]
pub struct RequestEnded {
    id: RequestId,
}

// what one person wants, as it stands now; the broker runs it as a schedule under the same id
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    id: RequestId,
    person: TelegramId,
    terms: Terms,
    notes: String,
    state: RequestState,
    // counts the changes to its terms and notes
    revision: u32,
    // counts the times the shopper had it run at once; the broker's daily runs aren't among them
    runs: u32,
    latest_change: LatestChange,
    // counts the times it was put, so a change made to an older one is refused
    version: u32,
}

impl Request {
    pub fn new(id: RequestId, person: TelegramId, terms: Terms, notes: &str) -> Self {
        Self {
            id,
            person,
            terms,
            notes: notes.to_owned(),
            state: RequestState::Searching,
            revision: 1,
            runs: 1,
            latest_change: LatestChange::Owed,
            version: 1,
        }
    }

    // a request as it was kept, all it has been through since it was started
    pub fn restored(
        self,
        state: RequestState,
        revision: u32,
        runs: u32,
        latest_change: LatestChange,
        version: u32,
    ) -> Self {
        Self {
            state,
            revision,
            runs,
            latest_change,
            version,
            ..self
        }
    }

    pub fn with_version(self, version: u32) -> Self {
        Self { version, ..self }
    }

    pub fn taken(self) -> Self {
        Self {
            latest_change: LatestChange::Taken,
            ..self
        }
    }

    // the request after a change, the same when the change is already so
    pub fn changed(self, change: &Change) -> Result<Self, RequestEnded> {
        match (self.state, change) {
            (RequestState::Ended, Change::End) => Ok(self),
            (RequestState::Ended, Change::Revise { .. } | Change::Pause | Change::Resume) => {
                Err(RequestEnded { id: self.id })
            }
            (RequestState::Searching | RequestState::Paused, Change::End) => Ok(Self {
                state: RequestState::Ended,
                latest_change: LatestChange::Owed,
                ..self
            }),

            (RequestState::Paused, Change::Pause) => Ok(self),
            (RequestState::Searching, Change::Pause) => Ok(Self {
                state: RequestState::Paused,
                latest_change: LatestChange::Owed,
                ..self
            }),

            (RequestState::Searching, Change::Resume) => Ok(self),
            (RequestState::Paused, Change::Resume) => Ok(Self {
                state: RequestState::Searching,
                runs: self.runs + 1,
                latest_change: LatestChange::Owed,
                ..self
            }),

            (RequestState::Searching | RequestState::Paused, Change::Revise { terms, notes }) => {
                let terms = terms.as_ref().unwrap_or(&self.terms).clone();
                let notes = notes.as_ref().unwrap_or(&self.notes).clone();

                if terms == self.terms && notes == self.notes {
                    return Ok(self);
                }

                // the broker never sees the notes, so a change to them alone owes it nothing
                if terms == self.terms {
                    return Ok(Self {
                        notes,
                        revision: self.revision + 1,
                        ..self
                    });
                }

                Ok(Self {
                    terms,
                    notes,
                    revision: self.revision + 1,
                    runs: self.runs + 1,
                    latest_change: LatestChange::Owed,
                    ..self
                })
            }
        }
    }

    // the request once the broker has a new database, which knows none of its orders: a search is run again, under an
    // order the old database never had, so what was found on the old ones is never taken for what is found now
    pub fn lost_by_broker(self) -> Self {
        match self.state {
            RequestState::Searching => Self {
                runs: self.runs + 1,
                latest_change: LatestChange::Owed,
                ..self
            },
            RequestState::Paused => Self {
                latest_change: LatestChange::Owed,
                ..self
            },
            RequestState::Ended => self,
        }
    }

    // the order its latest run publishes: asked for again, the run has already happened
    pub fn run_order(&self) -> Uuid {
        Uuid::new_v5(&self.id.0, format!("run/{}", self.runs).as_bytes())
    }

    pub fn id(&self) -> RequestId {
        self.id
    }

    pub fn person(&self) -> TelegramId {
        self.person
    }

    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    pub fn state(&self) -> RequestState {
        self.state
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn runs(&self) -> u32 {
        self.runs
    }

    pub fn latest_change(&self) -> LatestChange {
        self.latest_change
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_change_counts_its_revision_and_run_and_one_already_so_changes_nothing() {
        let john = TelegramId::new(100);
        let turn = TurnId::new(TelegramId::new(1), john, MessageNumber::new(8));
        let started =
            Request::new(turn.request(1), john, Terms::new(r#"{"want":"sofa"}"#), "").taken();

        let new_notes = Change::Revise {
            terms: None,
            notes: Some("No leather".to_owned()),
        };
        let new_terms = Change::Revise {
            terms: Some(Terms::new(r#"{"want":"grey sofa"}"#)),
            notes: None,
        };
        let changes = [
            ("started", None),
            ("new notes", Some(&new_notes)),
            ("the same notes", Some(&new_notes)),
            ("new terms", Some(&new_terms)),
            ("the same terms", Some(&new_terms)),
            ("pause", Some(&Change::Pause)),
            ("pause again", Some(&Change::Pause)),
            ("resume", Some(&Change::Resume)),
            ("resume again", Some(&Change::Resume)),
            ("end", Some(&Change::End)),
            ("end again", Some(&Change::End)),
        ];

        let mut request = started;
        let mut lines = Vec::new();
        for (name, change) in changes {
            if let Some(change) = change {
                request = request.changed(change).unwrap();
            }
            lines.push(format!(
                "{name}: {:?}, revision {}, run {}, {:?}",
                request.state(),
                request.revision(),
                request.runs(),
                request.latest_change()
            ));
            // the broker takes each change before the next
            request = request.taken();
        }
        let revived = request.clone().changed(&Change::Resume);

        assert_eq!(
            lines,
            [
                "started: Searching, revision 1, run 1, Taken",
                "new notes: Searching, revision 2, run 1, Taken",
                "the same notes: Searching, revision 2, run 1, Taken",
                "new terms: Searching, revision 3, run 2, Owed",
                "the same terms: Searching, revision 3, run 2, Taken",
                "pause: Paused, revision 3, run 2, Owed",
                "pause again: Paused, revision 3, run 2, Taken",
                "resume: Searching, revision 3, run 3, Owed",
                "resume again: Searching, revision 3, run 3, Taken",
                "end: Ended, revision 3, run 3, Owed",
                "end again: Ended, revision 3, run 3, Taken",
            ]
        );
        assert_eq!(revived, Err(RequestEnded { id: request.id() }));
    }

    #[test]
    fn a_turn_taken_again_names_its_requests_as_before_and_no_other_turn_does() {
        let bot = TelegramId::new(1);
        let john = TelegramId::new(100);
        let turn = TurnId::new(bot, john, MessageNumber::new(8));

        let names = [
            turn.request(1),
            turn.request(2),
            TurnId::new(bot, john, MessageNumber::new(9)).request(1),
            TurnId::new(bot, TelegramId::new(200), MessageNumber::new(8)).request(1),
            TurnId::new(TelegramId::new(2), john, MessageNumber::new(8)).request(1),
        ];
        let distinct = names.iter().collect::<std::collections::HashSet<_>>();

        assert_eq!(
            TurnId::new(bot, john, MessageNumber::new(8)).request(1),
            names[0]
        );
        assert_eq!(distinct.len(), names.len());
    }
}
