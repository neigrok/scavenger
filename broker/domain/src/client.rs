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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Seeker,
    Finder,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Seeker => "seeker",
            Role::Finder => "finder",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Client {
    id: ClientId,
    role: Role,
}

impl Client {
    pub fn new(id: ClientId, role: Role) -> Self {
        Self { id, role }
    }

    pub fn id(&self) -> &ClientId {
        &self.id
    }

    pub fn role(&self) -> Role {
        self.role
    }
}
