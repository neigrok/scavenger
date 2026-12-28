use std::fmt;

// the short names an agent types: they are given once and never to another
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderNumber(i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemNumber(i64);

// counts everything any ad ever said, in the order it was heard
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TellingNumber(i64);

// how far an answer told what is new: of one order, or of all
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    order: Option<OrderNumber>,
    through: TellingNumber,
}

#[derive(Debug, thiserror::Error)]
pub enum NumberError {
    #[error("{0:?} isn't an order: orders look like o3, and `scout orders` lists them")]
    Order(String),
    #[error("{0:?} isn't an item: items look like i17, and `scout list` lists them")]
    Item(String),
    #[error("{0:?} isn't a cursor: `scout new` ends with one, such as o3.42 or 42")]
    Cursor(String),
}

impl OrderNumber {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn parsed(text: &str) -> Result<Self, NumberError> {
        let number = text.strip_prefix('o').and_then(|digits| digits.parse().ok());

        number.map(Self).ok_or_else(|| NumberError::Order(text.to_owned()))
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

impl ItemNumber {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn parsed(text: &str) -> Result<Self, NumberError> {
        let number = text.strip_prefix('i').and_then(|digits| digits.parse().ok());

        number.map(Self).ok_or_else(|| NumberError::Item(text.to_owned()))
    }

    pub fn value(self) -> i64 {
        self.0
    }

    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl TellingNumber {
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    pub fn value(self) -> i64 {
        self.0
    }

    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

impl Cursor {
    pub fn new(order: Option<OrderNumber>, through: TellingNumber) -> Self {
        Self { order, through }
    }

    pub fn parsed(text: &str) -> Result<Self, NumberError> {
        let unreadable = || NumberError::Cursor(text.to_owned());
        let (order, through) = match text.split_once('.') {
            Some((order, through)) => {
                let order = OrderNumber::parsed(order).map_err(|_| unreadable())?;

                (Some(order), through)
            }
            None => (None, text),
        };
        let through = through.parse().map_err(|_| unreadable())?;

        Ok(Self::new(order, TellingNumber(through)))
    }

    pub fn order(self) -> Option<OrderNumber> {
        self.order
    }

    pub fn through(self) -> TellingNumber {
        self.through
    }
}

impl fmt::Display for OrderNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "o{}", self.0)
    }
}

impl fmt::Display for ItemNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "i{}", self.0)
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.order {
            Some(order) => write!(f, "{order}.{}", self.through.0),
            None => write!(f, "{}", self.through.0),
        }
    }
}
