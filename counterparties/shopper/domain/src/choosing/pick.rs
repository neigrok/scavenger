use crate::buying::offer::Money;
use crate::buying::value::Number;
use crate::listing::ListingNumber;

// what an offer is told to its person as
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Take,
    // the best there is, and still not one to take
    Nearest,
    Next,
    // it would be the one to take if its seller answers well
    AskFirst,
}

impl Role {
    pub fn all() -> [Role; 4] {
        [Role::Take, Role::Nearest, Role::Next, Role::AskFirst]
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Take => "take",
            Role::Nearest => "nearest",
            Role::Next => "next",
            Role::AskFirst => "ask_first",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::all().into_iter().find(|role| role.name() == name)
    }

    pub fn is_first(self) -> bool {
        match self {
            Role::Take | Role::Nearest => true,
            Role::Next | Role::AskFirst => false,
        }
    }
}

// one offer as its agent tells it. Its price is its ad's; what such offers ask and what a year with it costs are the
// agent's own estimates, in the same currency
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    listing: ListingNumber,
    role: Role,
    name: String,
    price: Option<Money>,
    usual_price: Option<Number>,
    cost_a_year: Option<Number>,
    speaks_for: Vec<String>,
    speaks_against: Vec<String>,
    to_ask: Vec<String>,
}

impl Picked {
    pub fn new(listing: ListingNumber, role: Role, name: &str) -> Self {
        Self {
            listing,
            role,
            name: name.trim().to_owned(),
            price: None,
            usual_price: None,
            cost_a_year: None,
            speaks_for: Vec::new(),
            speaks_against: Vec::new(),
            to_ask: Vec::new(),
        }
    }

    pub fn estimated_at(self, usual_price: Option<Number>, cost_a_year: Option<Number>) -> Self {
        Self {
            usual_price,
            cost_a_year,
            ..self
        }
    }

    pub fn argued(
        self,
        speaks_for: Vec<String>,
        speaks_against: Vec<String>,
        to_ask: Vec<String>,
    ) -> Self {
        Self {
            speaks_for,
            speaks_against,
            to_ask,
            ..self
        }
    }

    pub fn priced(self, price: Option<Money>) -> Self {
        Self { price, ..self }
    }

    pub fn listing(&self) -> ListingNumber {
        self.listing
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn price(&self) -> Option<&Money> {
        self.price.as_ref()
    }

    pub fn usual_price(&self) -> Option<Money> {
        self.in_its_currency(self.usual_price)
    }

    pub fn cost_a_year(&self) -> Option<Money> {
        self.in_its_currency(self.cost_a_year)
    }

    pub fn speaks_for(&self) -> &[String] {
        &self.speaks_for
    }

    pub fn speaks_against(&self) -> &[String] {
        &self.speaks_against
    }

    pub fn to_ask(&self) -> &[String] {
        &self.to_ask
    }

    fn in_its_currency(&self, amount: Option<Number>) -> Option<Money> {
        let price = self.price.as_ref()?;

        amount.map(|amount| Money::new(amount, price.currency().clone()))
    }
}

// what an agent came to by its own judgement: one offer and at most one beside it, and why in words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    words: String,
    offers: Vec<Picked>,
    seen: usize,
    // the sources that may have more than was seen
    unfinished: Vec<String>,
}

impl Pick {
    pub fn new(words: &str, offers: Vec<Picked>, seen: usize, unfinished: Vec<String>) -> Self {
        Self {
            words: words.trim().to_owned(),
            offers,
            seen,
            unfinished,
        }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn offers(&self) -> &[Picked] {
        &self.offers
    }

    pub fn offer(&self, listing: ListingNumber) -> Option<&Picked> {
        self.offers.iter().find(|offer| offer.listing == listing)
    }

    pub fn seen(&self) -> usize {
        self.seen
    }

    pub fn unfinished(&self) -> &[String] {
        &self.unfinished
    }
}
