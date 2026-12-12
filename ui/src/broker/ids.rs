use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use uuid::Uuid;

const PATH_SEGMENT: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seq(u64);

impl Seq {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogId(String);

impl LogId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

pub trait OrderIds: Send + Sync {
    fn new_order_id(&self) -> OrderId;
}

pub struct RandomOrderIds;

impl OrderIds for RandomOrderIds {
    fn new_order_id(&self) -> OrderId {
        OrderId::new(Uuid::new_v4())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleId(Uuid);

impl ScheduleId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientId(String);

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't a client id: 1 to 64 characters of a-z, 0-9 and -")]
pub struct InvalidClientId(String);

impl ClientId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn typed(id: String) -> Result<Self, InvalidClientId> {
        let allowed = |character: char| matches!(character, 'a'..='z' | '0'..='9' | '-');
        if id.is_empty() || id.len() > 64 || !id.chars().all(allowed) {
            return Err(InvalidClientId(id));
        }

        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileName(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{name:?} isn't a file name: {reason}")]
pub struct InvalidFileName {
    name: String,
    reason: &'static str,
}

impl FileName {
    pub fn new(name: String) -> Result<Self, InvalidFileName> {
        let invalid = |reason: &'static str| InvalidFileName {
            name: name.clone(),
            reason,
        };

        if name.len() > 1024 {
            return Err(invalid("it is over 1024 bytes"));
        }
        if name.contains('\\') || name.chars().any(char::is_control) {
            return Err(invalid("it holds a backslash or a control character"));
        }
        for segment in name.split('/') {
            match segment {
                "" => return Err(invalid("it has an empty segment")),
                "." | ".." => return Err(invalid("it has a `.` or `..` segment")),
                _ if segment.len() > 255 => return Err(invalid("it has a segment over 255 bytes")),
                _ => {}
            }
        }

        Ok(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn path(&self) -> String {
        self.0
            .split('/')
            .map(|segment| utf8_percent_encode(segment, PATH_SEGMENT).to_string())
            .collect::<Vec<_>>()
            .join("/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_follows_the_brokers_segment_rules_and_encodes_each_segment() {
        let named = FileName::new("photos/front 1 & #2.jpg".to_string()).unwrap();
        let refused = [
            "",
            "/photo.jpg",
            "photos//1.jpg",
            "../finders",
            "photos/./1.jpg",
            "a\\b",
        ]
        .map(|name| FileName::new(name.to_string()).unwrap_err().to_string());

        assert_eq!(named.path(), "photos/front%201%20%26%20%232.jpg");
        assert_eq!(
            refused,
            [
                "\"\" isn't a file name: it has an empty segment",
                "\"/photo.jpg\" isn't a file name: it has an empty segment",
                "\"photos//1.jpg\" isn't a file name: it has an empty segment",
                "\"../finders\" isn't a file name: it has a `.` or `..` segment",
                "\"photos/./1.jpg\" isn't a file name: it has a `.` or `..` segment",
                "\"a\\\\b\" isn't a file name: it holds a backslash or a control character",
            ]
        );
    }
}
