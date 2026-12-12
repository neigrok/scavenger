#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientId(String);

impl ClientId {
    pub fn new(id: String) -> Self {
        Self(id)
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
