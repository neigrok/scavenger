use time::OffsetDateTime;

use crate::placing::findings::{Envelope, Finding, StoredFile};
use crate::placing::ids::{ClientId, OrderId, Seq};

#[derive(Clone, Debug)]
pub struct Slot {
    order_id: OrderId,
    n: u64,
    holder: ClientId,
    files: Vec<StoredFile>,
    reserved_at: OffsetDateTime,
    end: Option<SlotEnd>,
}

#[derive(Clone, Debug)]
pub enum SlotEnd {
    Ready {
        at: OffsetDateTime,
        envelope: Envelope,
        posted_seq: Seq,
    },
    Released {
        at: OffsetDateTime,
    },
    Expired {
        at: OffsetDateTime,
    },
}

impl Slot {
    pub fn new(
        order_id: OrderId,
        n: u64,
        holder: ClientId,
        files: Vec<StoredFile>,
        reserved_at: OffsetDateTime,
        end: Option<SlotEnd>,
    ) -> Self {
        Self {
            order_id,
            n,
            holder,
            files,
            reserved_at,
            end,
        }
    }

    pub fn n(&self) -> u64 {
        self.n
    }

    pub fn holder(&self) -> &ClientId {
        &self.holder
    }

    pub fn files(&self) -> &[StoredFile] {
        &self.files
    }

    pub fn reserved_at(&self) -> OffsetDateTime {
        self.reserved_at
    }

    pub fn end(&self) -> Option<&SlotEnd> {
        self.end.as_ref()
    }

    pub fn state(&self) -> SlotState {
        match self.end {
            None => SlotState::Open,
            Some(SlotEnd::Ready { .. }) => SlotState::Ready,
            Some(SlotEnd::Released { .. }) => SlotState::Released,
            Some(SlotEnd::Expired { .. }) => SlotState::Expired,
        }
    }

    pub fn finding(&self) -> Option<Finding> {
        match &self.end {
            Some(SlotEnd::Ready {
                envelope,
                posted_seq,
                ..
            }) => Some(Finding::new(
                self.order_id,
                self.n,
                self.holder.clone(),
                self.files.clone(),
                envelope.clone(),
                *posted_seq,
            )),
            Some(SlotEnd::Released { .. } | SlotEnd::Expired { .. }) | None => None,
        }
    }
}

impl SlotEnd {
    pub fn at(&self) -> OffsetDateTime {
        match self {
            SlotEnd::Ready { at, .. } | SlotEnd::Released { at } | SlotEnd::Expired { at } => *at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    Open,
    Ready,
    Released,
    Expired,
}

impl SlotState {
    pub fn all() -> [SlotState; 4] {
        [
            SlotState::Open,
            SlotState::Ready,
            SlotState::Released,
            SlotState::Expired,
        ]
    }

    pub fn parsed(name: &str) -> Option<SlotState> {
        Self::all().into_iter().find(|state| state.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            SlotState::Open => "open",
            SlotState::Ready => "ready",
            SlotState::Released => "released",
            SlotState::Expired => "expired",
        }
    }
}
