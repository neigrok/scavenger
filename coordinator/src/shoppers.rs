use subtle::ConstantTimeEq;

use crate::error::Error;

// one of the shoppers behind the bot: the letter its messages are marked with, and the token it calls with
#[derive(Clone, Debug)]
pub struct Shopper {
    name: String,
    token: String,
}

impl Shopper {
    pub fn new(name: &str, token: &str) -> Self {
        Self {
            name: name.to_owned(),
            token: token.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn mark(&self) -> String {
        format!("({})", self.name)
    }
}

#[derive(Clone, Debug)]
pub struct Shoppers {
    shoppers: Vec<Shopper>,
}

impl Shoppers {
    pub fn new(shoppers: Vec<Shopper>) -> Result<Self, Error> {
        if shoppers.is_empty() {
            return Err(Error::Shoppers("there is none".to_owned()));
        }

        for (index, shopper) in shoppers.iter().enumerate() {
            if shopper.name.trim().is_empty() || shopper.token.trim().is_empty() {
                return Err(Error::Shoppers("one has no name or no token".to_owned()));
            }

            let mut before = shoppers[..index].iter();
            if before.any(|other| other.name == shopper.name || other.token == shopper.token) {
                return Err(Error::Shoppers(format!(
                    "{} has the name or the token of another",
                    shopper.name
                )));
            }
        }

        Ok(Self { shoppers })
    }

    pub fn by_token(&self, token: &str) -> Option<&Shopper> {
        self.shoppers.iter().find(|shopper| shopper.token.as_bytes().ct_eq(token.as_bytes()).into())
    }

    // one alone needs no mark to be told by
    pub fn are_several(&self) -> bool {
        self.shoppers.len() > 1
    }

    // the one a message is part of the talk with, or all of them when it is with none in particular
    pub fn addressed(&self, owner: Option<&str>) -> Vec<&Shopper> {
        match self.shoppers.iter().find(|shopper| Some(shopper.name.as_str()) == owner) {
            Some(shopper) => vec![shopper],
            None => self.shoppers.iter().collect(),
        }
    }
}
