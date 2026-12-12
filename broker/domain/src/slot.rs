use time::OffsetDateTime;
use unicode_normalization::is_nfc;
use uuid::Uuid;

use crate::batch::{Batch, Outcome, Write};
use crate::client::ClientId;
use crate::event::Event;
use crate::order::{Order, OrderId, OrderState, ReservationId, SlotNumber};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId(Uuid);

impl FileId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileKey {
    order_id: OrderId,
    n: SlotNumber,
    file_id: FileId,
}

impl FileKey {
    pub fn new(order_id: OrderId, n: SlotNumber, file_id: FileId) -> Self {
        Self {
            order_id,
            n,
            file_id,
        }
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn n(&self) -> SlotNumber {
        self.n
    }

    pub fn file_id(&self) -> FileId {
        self.file_id
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileName(String);

impl FileName {
    pub fn new(name: String) -> Self {
        Self(name)
    }

    pub fn parse(name: &str) -> Result<FileName, FileNameError> {
        if name.len() > 1024 {
            return Err(FileNameError::Length {
                name: name.to_string(),
                length: name.len(),
            });
        }

        if let Some(character) =
            name.chars().find(|character| *character == '\\' || character.is_control())
        {
            return Err(FileNameError::Character {
                name: name.to_string(),
                character,
            });
        }

        let bad_segment = name.split('/').find(|segment| {
            segment.is_empty() || *segment == "." || *segment == ".." || segment.len() > 255
        });
        if let Some(segment) = bad_segment {
            return Err(FileNameError::Segment {
                name: name.to_string(),
                segment: segment.to_string(),
            });
        }

        if !is_nfc(name) {
            return Err(FileNameError::NotNfc(name.to_string()));
        }

        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn folded(&self) -> String {
        self.0.to_lowercase()
    }

    pub fn is_folder_of(&self, other: &FileName) -> bool {
        other.folded().starts_with(&format!("{}/", self.folded()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFile {
    key: FileKey,
    name: FileName,
    media_type: String,
    size: u64,
    sha256: String,
    uploaded_at: OffsetDateTime,
}

impl SlotFile {
    pub fn new(
        key: FileKey,
        name: FileName,
        media_type: String,
        size: u64,
        sha256: String,
        uploaded_at: OffsetDateTime,
    ) -> Self {
        Self {
            key,
            name,
            media_type,
            size,
            sha256,
            uploaded_at,
        }
    }

    pub fn key(&self) -> FileKey {
        self.key
    }

    pub fn name(&self) -> &FileName {
        &self.name
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn uploaded_at(&self) -> OffsetDateTime {
        self.uploaded_at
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

    pub fn name(self) -> &'static str {
        match self {
            SlotState::Open => "open",
            SlotState::Ready => "ready",
            SlotState::Released => "released",
            SlotState::Expired => "expired",
        }
    }

    pub fn from_name(name: &str) -> Option<SlotState> {
        SlotState::all().into_iter().find(|state| state.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotEnd {
    Ready { at: OffsetDateTime },
    Released { at: OffsetDateTime },
    Expired { at: OffsetDateTime },
}

impl SlotEnd {
    pub fn new(state: SlotState, at: OffsetDateTime) -> Option<SlotEnd> {
        match state {
            SlotState::Open => None,
            SlotState::Ready => Some(SlotEnd::Ready { at }),
            SlotState::Released => Some(SlotEnd::Released { at }),
            SlotState::Expired => Some(SlotEnd::Expired { at }),
        }
    }

    pub fn state(self) -> SlotState {
        match self {
            SlotEnd::Ready { .. } => SlotState::Ready,
            SlotEnd::Released { .. } => SlotState::Released,
            SlotEnd::Expired { .. } => SlotState::Expired,
        }
    }

    pub fn at(self) -> OffsetDateTime {
        match self {
            SlotEnd::Ready { at } | SlotEnd::Released { at } | SlotEnd::Expired { at } => at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    order_id: OrderId,
    n: SlotNumber,
    holder: ClientId,
    reservation: ReservationId,
    reserved_at: OffsetDateTime,
    end: Option<SlotEnd>,
    files: Vec<SlotFile>,
}

impl Slot {
    pub fn new(
        order_id: OrderId,
        n: SlotNumber,
        holder: ClientId,
        reservation: ReservationId,
        reserved_at: OffsetDateTime,
        end: Option<SlotEnd>,
        files: Vec<SlotFile>,
    ) -> Self {
        Self {
            order_id,
            n,
            holder,
            reservation,
            reserved_at,
            end,
            files,
        }
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn n(&self) -> SlotNumber {
        self.n
    }

    pub fn holder(&self) -> &ClientId {
        &self.holder
    }

    pub fn reservation(&self) -> ReservationId {
        self.reservation
    }

    pub fn reserved_at(&self) -> OffsetDateTime {
        self.reserved_at
    }

    pub fn end(&self) -> Option<SlotEnd> {
        self.end
    }

    pub fn files(&self) -> &[SlotFile] {
        &self.files
    }

    pub fn state(&self) -> SlotState {
        match self.end {
            Some(end) => end.state(),
            None => SlotState::Open,
        }
    }

    pub fn check_upload(
        &self,
        order: &Order,
        by: &ClientId,
        name: &str,
        now: OffsetDateTime,
    ) -> Result<FileName, SlotError> {
        self.check_writable(order, by, now)?;

        Ok(FileName::parse(name)?)
    }

    pub fn add_file(
        self,
        order: &Order,
        by: &ClientId,
        file: SlotFile,
        now: OffsetDateTime,
    ) -> Result<Outcome<Slot>, SlotError> {
        self.check_writable(order, by, now)?;

        let folded = file.name.folded();
        let (replaced, mut kept): (Vec<SlotFile>, Vec<SlotFile>) =
            self.files.into_iter().partition(|kept| kept.name.folded() == folded);

        let clash = kept
            .iter()
            .find(|kept| kept.name.is_folder_of(&file.name) || file.name.is_folder_of(&kept.name));
        if let Some(clash) = clash {
            return Err(SlotError::FolderClash {
                name: file.name.0,
                other: clash.name.0.clone(),
            });
        }

        if kept.len() >= 1000 {
            return Err(SlotError::Full {
                order_id: self.order_id,
                n: self.n,
            });
        }

        let mut batch = Batch::new();
        for replaced in replaced {
            batch.write(Write::DiscardedFile {
                key: replaced.key,
                at: now,
            });
        }
        batch.write(Write::NewSlotFile(file.clone()));

        kept.push(file);
        Ok(Outcome::new(
            Slot {
                files: kept,
                ..self
            },
            batch,
        ))
    }

    pub fn remove_file(
        self,
        order: &Order,
        by: &ClientId,
        name: &str,
        now: OffsetDateTime,
    ) -> Result<Outcome<Slot>, SlotError> {
        self.check_writable(order, by, now)?;
        let name = FileName::parse(name)?;

        let folded = name.folded();
        let (removed, kept): (Vec<SlotFile>, Vec<SlotFile>) =
            self.files.into_iter().partition(|kept| kept.name.folded() == folded);

        let mut batch = Batch::new();
        for removed in removed {
            batch.write(Write::DiscardedFile {
                key: removed.key,
                at: now,
            });
        }

        Ok(Outcome::new(
            Slot {
                files: kept,
                ..self
            },
            batch,
        ))
    }

    pub fn release(
        self,
        order: &Order,
        by: &ClientId,
        now: OffsetDateTime,
    ) -> Result<Outcome<Slot>, SlotError> {
        if &self.holder == by && self.state() == SlotState::Released {
            return Ok(Outcome::new(self, Batch::new()));
        }
        self.check_writable(order, by, now)?;

        let mut batch = Batch::new();
        for file in &self.files {
            batch.write(Write::DiscardedFile {
                key: file.key,
                at: now,
            });
        }

        let released = Slot {
            end: Some(SlotEnd::Released { at: now }),
            files: Vec::new(),
            ..self
        };
        batch.write(Write::ChangedSlot(released.clone()));
        batch.record(Event::SlotReleased(released.clone()));

        Ok(Outcome::new(released, batch))
    }

    fn check_writable(
        &self,
        order: &Order,
        by: &ClientId,
        now: OffsetDateTime,
    ) -> Result<(), SlotError> {
        if &self.holder != by {
            return Err(SlotError::NotHolder {
                order_id: self.order_id,
                n: self.n,
                holder: self.holder.clone(),
            });
        }

        let state = match (self.end, order.state(now)) {
            (Some(end), _) => end.state(),
            (None, OrderState::Active) => return Ok(()),
            (None, OrderState::Expired | OrderState::Cancelled) => SlotState::Expired,
        };

        Err(SlotError::NotOpen {
            order_id: self.order_id,
            n: self.n,
            state,
        })
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileNameError {
    #[error("file name {name:?} is {length} bytes, over its limit of 1024")]
    Length { name: String, length: usize },
    #[error(
        "file name {name:?} holds {character:?}, and a name holds no backslash or control character"
    )]
    Character { name: String, character: char },
    #[error(
        "file name {name:?} has the segment {segment:?}, and a segment is 1 to 255 bytes, never . or .."
    )]
    Segment { name: String, segment: String },
    #[error("file name {0:?} isn't in Unicode NFC")]
    NotNfc(String),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SlotError {
    #[error("slot {} of order {} is held by {}", .n.value(), .order_id.value(), .holder.as_str())]
    NotHolder {
        order_id: OrderId,
        n: SlotNumber,
        holder: ClientId,
    },
    #[error("slot {} of order {} is {}, and only an open slot can change", .n.value(), .order_id.value(), .state.name())]
    NotOpen {
        order_id: OrderId,
        n: SlotNumber,
        state: SlotState,
    },
    #[error(transparent)]
    Name(#[from] FileNameError),
    #[error(
        "file name {name:?} and {other:?} can't share a slot: one would be a folder of the other"
    )]
    FolderClash { name: String, other: String },
    #[error("slot {} of order {} holds 1000 files, its limit", .n.value(), .order_id.value())]
    Full { order_id: OrderId, n: SlotNumber },
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::{
        FileId, FileKey, FileName, FileNameError, Slot, SlotEnd, SlotError, SlotFile, SlotState,
    };
    use crate::batch::{Batch, Write};
    use crate::client::ClientId;
    use crate::event::Event;
    use crate::order::{Content, Order, OrderId, OrderTerms, ReservationId, SlotNumber};

    fn client(id: &str) -> ClientId {
        ClientId::new(id.to_string())
    }

    fn camry_order() -> Order {
        let terms = OrderTerms::new(
            datetime!(2026-01-01 10:00 UTC),
            Content::new("{}".to_string(), "{}".to_string()),
        );

        Order::new(
            OrderId::new(Uuid::from_u128(1)),
            client("john-seeker"),
            datetime!(2026-01-01 9:00 UTC),
            terms,
            None,
            SlotNumber::new(2),
            vec![],
        )
    }

    fn file(id: u128, name: &str, at: OffsetDateTime) -> SlotFile {
        let key = FileKey::new(
            OrderId::new(Uuid::from_u128(1)),
            SlotNumber::new(1),
            FileId::new(Uuid::from_u128(id)),
        );

        SlotFile::new(
            key,
            FileName::new(name.to_string()),
            "image/jpeg".to_string(),
            100,
            "0".repeat(64),
            at,
        )
    }

    #[test]
    fn a_file_name_is_nfc_segments_of_1_to_255_bytes_without_backslash_or_control_character() {
        let long_segment = "a".repeat(256);
        let long_name = ["a"; 513].join("/");
        let names = [
            "photos/1.jpg",
            "café.txt",
            "",
            "/page.html",
            "photos/",
            "photos//1.jpg",
            "photos/../1.jpg",
            "./page.html",
            "photos\\1.jpg",
            "page\u{7}.html",
            &long_segment,
            &long_name,
            "cafe\u{301}.txt",
        ];

        let parsed = names.map(|name| FileName::parse(name).map(|name| name.as_str().to_string()));

        let segment = |name: &str, segment: &str| {
            Err(FileNameError::Segment {
                name: name.to_string(),
                segment: segment.to_string(),
            })
        };
        assert_eq!(
            parsed,
            [
                Ok("photos/1.jpg".to_string()),
                Ok("café.txt".to_string()),
                segment("", ""),
                segment("/page.html", ""),
                segment("photos/", ""),
                segment("photos//1.jpg", ""),
                segment("photos/../1.jpg", ".."),
                segment("./page.html", "."),
                Err(FileNameError::Character {
                    name: "photos\\1.jpg".to_string(),
                    character: '\\'
                }),
                Err(FileNameError::Character {
                    name: "page\u{7}.html".to_string(),
                    character: '\u{7}'
                }),
                segment(&long_segment, &long_segment),
                Err(FileNameError::Length {
                    name: long_name.clone(),
                    length: 1025
                }),
                Err(FileNameError::NotNfc("cafe\u{301}.txt".to_string())),
            ]
        );
    }

    #[test]
    fn a_slot_takes_files_from_its_holder_while_open_and_names_compare_ignoring_case() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let jane = client("jane-finder");
        let order = camry_order();
        let order_id = OrderId::new(Uuid::from_u128(1));
        let n = SlotNumber::new(1);
        let photo = file(10, "photo.jpg", quarter_past);
        let slot = Slot::new(
            order_id,
            n,
            jane.clone(),
            ReservationId::new(Uuid::from_u128(5)),
            datetime!(2026-01-01 9:10 UTC),
            None,
            vec![photo.clone()],
        );

        let (replaced, replacing_batch) = slot
            .clone()
            .add_file(
                &order,
                &jane,
                file(11, "Photo.JPG", quarter_past),
                quarter_past,
            )
            .unwrap()
            .into_parts();
        let (removed, removing_batch) = replaced
            .clone()
            .remove_file(&order, &jane, "PHOTO.jpg", quarter_past)
            .unwrap()
            .into_parts();
        let removed_again = removed
            .clone()
            .remove_file(&order, &jane, "photo.jpg", quarter_past)
            .unwrap()
            .into_parts();

        assert_eq!(
            replaced.files().iter().map(|file| file.name().as_str()).collect::<Vec<_>>(),
            ["Photo.JPG"]
        );
        assert_eq!(
            replacing_batch.writes(),
            [
                Write::DiscardedFile {
                    key: photo.key(),
                    at: quarter_past
                },
                Write::NewSlotFile(file(11, "Photo.JPG", quarter_past))
            ]
        );
        assert_eq!(
            removing_batch.writes(),
            [Write::DiscardedFile {
                key: file(11, "Photo.JPG", quarter_past).key(),
                at: quarter_past
            }]
        );
        assert_eq!(removed_again, (removed, Batch::new()));

        let ready = Slot::new(
            order_id,
            n,
            jane.clone(),
            ReservationId::new(Uuid::from_u128(5)),
            datetime!(2026-01-01 9:10 UTC),
            Some(SlotEnd::Ready { at: quarter_past }),
            vec![photo.clone()],
        );
        assert_eq!(
            [
                slot.check_upload(&order, &client("joe-finder"), "page.html", quarter_past).err(),
                slot.check_upload(&order, &jane, "page.html", eleven).err(),
                ready.check_upload(&order, &jane, "page.html", quarter_past).err(),
                slot.check_upload(&order, &jane, "../page.html", quarter_past).err(),
                slot.clone()
                    .add_file(
                        &order,
                        &jane,
                        file(12, "PHOTO.JPG/1.jpg", quarter_past),
                        quarter_past
                    )
                    .err(),
                slot.check_upload(&order, &jane, "page.html", quarter_past).err(),
            ],
            [
                Some(SlotError::NotHolder {
                    order_id,
                    n,
                    holder: jane.clone()
                }),
                Some(SlotError::NotOpen {
                    order_id,
                    n,
                    state: SlotState::Expired
                }),
                Some(SlotError::NotOpen {
                    order_id,
                    n,
                    state: SlotState::Ready
                }),
                Some(SlotError::Name(FileNameError::Segment {
                    name: "../page.html".to_string(),
                    segment: "..".to_string()
                })),
                Some(SlotError::FolderClash {
                    name: "PHOTO.JPG/1.jpg".to_string(),
                    other: "photo.jpg".to_string()
                }),
                None,
            ]
        );
    }

    #[test]
    fn a_slot_is_released_once_by_its_holder_while_open_and_its_files_are_discarded() {
        let quarter_past = datetime!(2026-01-01 9:15 UTC);
        let half_past = datetime!(2026-01-01 9:30 UTC);
        let eleven = datetime!(2026-01-01 11:00 UTC);
        let jane = client("jane-finder");
        let order = camry_order();
        let order_id = OrderId::new(Uuid::from_u128(1));
        let n = SlotNumber::new(1);
        let slot = |end: Option<SlotEnd>| {
            Slot::new(
                order_id,
                n,
                jane.clone(),
                ReservationId::new(Uuid::from_u128(5)),
                datetime!(2026-01-01 9:10 UTC),
                end,
                vec![file(10, "photo.jpg", quarter_past)],
            )
        };

        let (released, batch) = slot(None).release(&order, &jane, half_past).unwrap().into_parts();
        let repeated = released.clone().release(&order, &jane, eleven).unwrap().into_parts();

        let expected = Slot::new(
            order_id,
            n,
            jane.clone(),
            ReservationId::new(Uuid::from_u128(5)),
            datetime!(2026-01-01 9:10 UTC),
            Some(SlotEnd::Released { at: half_past }),
            vec![],
        );
        assert_eq!(released, expected);
        assert_eq!(
            batch.writes(),
            [
                Write::DiscardedFile {
                    key: file(10, "photo.jpg", quarter_past).key(),
                    at: half_past
                },
                Write::ChangedSlot(expected.clone()),
            ]
        );
        assert_eq!(batch.events(), [Event::SlotReleased(expected.clone())]);
        assert_eq!(repeated, (expected.clone(), Batch::new()));

        let refusals = [
            expected.release(&order, &client("joe-finder"), eleven).err(),
            slot(Some(SlotEnd::Ready { at: quarter_past })).release(&order, &jane, half_past).err(),
            slot(None).release(&order, &jane, eleven).err(),
        ];
        assert_eq!(
            refusals,
            [
                Some(SlotError::NotHolder {
                    order_id,
                    n,
                    holder: jane.clone()
                }),
                Some(SlotError::NotOpen {
                    order_id,
                    n,
                    state: SlotState::Ready
                }),
                Some(SlotError::NotOpen {
                    order_id,
                    n,
                    state: SlotState::Expired
                }),
            ]
        );
    }
}
