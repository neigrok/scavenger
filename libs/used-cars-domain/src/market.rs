// where the cars are sold: its name, its site's address, and what its record of an ad shows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Market {
    name: &'static str,
    domain: &'static str,
    shows: &'static str,
}

impl Market {
    pub const fn new(name: &'static str, domain: &'static str, shows: &'static str) -> Self {
        Self {
            name,
            domain,
            shows,
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn domain(&self) -> &'static str {
        self.domain
    }

    pub fn shows(&self) -> &'static str {
        self.shows
    }

    // what the market is called where a name is no place for capitals: the client at the broker, an item's key
    pub fn key(&self) -> String {
        self.name.to_lowercase()
    }
}
