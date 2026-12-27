use std::fmt;

use uuid::Uuid;

// 64 lowercase hex characters
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256(String);

impl Sha256 {
    pub fn new(hex: String) -> Self {
        Self(hex)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);

        (text.len() == 64 && text.bytes().all(is_hex)).then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// what a counterparty knows a thing by before it has it: a photo by the hash of its address, an ad by the hash of its
// line in a list. The broker only compares them, each counterparty's with its own
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fingerprint(Sha256);

impl Fingerprint {
    pub fn new(hash: Sha256) -> Self {
        Self(hash)
    }

    pub fn parse(text: &str) -> Option<Self> {
        Sha256::parse(text).map(Self)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobId(Uuid);

impl BlobId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

// bytes the broker keeps once, however many files hold them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blob {
    id: BlobId,
    sha256: Sha256,
    size: u64,
}

impl Blob {
    pub fn new(id: BlobId, sha256: Sha256, size: u64) -> Self {
        Self { id, sha256, size }
    }

    pub fn id(&self) -> BlobId {
        self.id
    }

    pub fn sha256(&self) -> &Sha256 {
        &self.sha256
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}
