#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientId(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("client id {0:?} must be 1 to 64 characters of a-z, 0-9 and -")]
pub struct MalformedClientId(String);

impl ClientId {
    pub fn new(id: String) -> Self {
        Self(id)
    }

    pub fn parse(id: &str) -> Result<ClientId, MalformedClientId> {
        let well_formed = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !well_formed {
            return Err(MalformedClientId(id.to_string()));
        }

        Ok(Self(id.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
