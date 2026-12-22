use llm::conversation::{Conversation, Message};
use shopper_domain::batch::{Batch, Write};
use shopper_domain::entry::{Entry, EntryNumber};
use shopper_domain::notice::Notice;
use shopper_domain::session::{Session, TurnId};
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::repositories::StoreError;
use crate::sessions::SessionTables;
use crate::sessions::journal::{recorded, restored};

// the chapter a session is in, as kept, with what a new turn opens with
pub struct Chapter {
    session: Session,
    entries: Vec<Entry>,
    kept: usize,
    next: EntryNumber,
}

impl Chapter {
    // a chapter opens anew once its transcript is past this many tokens, counted at four characters each
    const MOST_TOKENS: usize = 100_000;

    pub async fn load(tables: SessionTables<'_>, session: Session) -> Result<Self, StoreError> {
        let entries = tables.entries.chapter(session.id(), session.chapter()).await?;
        let next = tables.entries.next_number(session.id()).await?;

        Ok(Self {
            session,
            kept: entries.len(),
            entries,
            next,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn next(&self) -> EntryNumber {
        self.next
    }

    // whether a turn may open in it: it is of the agent's edition, not too long, and was not left in a state the model's
    // API refuses to go on from
    pub fn goes_on(&self, edition: &str) -> bool {
        let letters =
            self.entries.iter().map(|entry| entry.blocks().chars().count()).sum::<usize>();
        let is_whole = restored(&self.entries)
            .is_ok_and(|messages| Conversation::takes_user_message(&messages));

        self.session.edition() == edition && letters / 4 <= Self::MOST_TOKENS && is_whole
    }

    pub fn followed_by(self, edition: &str, recap: &str) -> Result<Self, StoreError> {
        Self {
            session: self.session.with_next_chapter(edition),
            entries: Vec::new(),
            kept: 0,
            next: self.next,
        }
        .with_message(&Message::User(recap.to_owned()))
    }

    pub fn with_message(mut self, message: &Message) -> Result<Self, StoreError> {
        let (role, clear_at, blocks) = recorded(message)
            .map_err(|error| StoreError::new("write a turn's opening", &error.to_string()))?;
        let entry = Entry::new(
            self.session.id(),
            self.session.chapter(),
            self.next,
            role,
            &blocks,
        )
        .with_clear_at(clear_at);

        self.next = self.next.next();
        self.entries.push(entry);

        Ok(self)
    }

    // how things stand while the turn is taken, forgotten at the next one
    pub fn with_standing(self, now: OffsetDateTime, lines: &[String]) -> Result<Self, StoreError> {
        let mut standing = vec![format!("It is {} in Dubai (UTC+4).", dubai_time(now))];
        standing.extend_from_slice(lines);

        self.with_message(&Message::TurnSystem(standing.join("\n")))
    }

    // the session claimed for the turn that reads these notices, and all it opens with
    pub fn claimed(self, notices: &[Notice]) -> Result<(Self, Batch), StoreError> {
        let turn = TurnId::new(Uuid::new_v4());
        let session = self
            .session
            .claim(turn)
            .map_err(|error| StoreError::new("claim a session", &error.to_string()))?;

        let mut batch = Batch::new();
        batch.write(Write::ChangedSession(session.clone()));
        for entry in &self.entries[self.kept..] {
            batch.write(Write::Entry(entry.clone()));
        }
        for notice in notices {
            batch.write(Write::TakenNotice(notice.clone().taken(turn)));
        }

        Ok((Self { session, ..self }, batch))
    }
}

pub fn dubai_time(at: OffsetDateTime) -> String {
    let offset = UtcOffset::from_hms(4, 0, 0).unwrap_or(UtcOffset::UTC);
    let dubai = at.to_offset(offset);

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dubai.year(),
        u8::from(dubai.month()),
        dubai.day(),
        dubai.hour(),
        dubai.minute()
    )
}
