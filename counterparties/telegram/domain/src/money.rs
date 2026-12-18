use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MoneyError {
    #[error("\"{amount}\" is not an amount")]
    NotAnAmount { amount: String },
    #[error("\"{currency}\" is not a currency code")]
    NotACurrency { currency: String },
}

// an ISO 4217 code: AED, USD
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency(String);

impl Currency {
    pub fn new(code: &str) -> Result<Self, MoneyError> {
        let code = code.trim();

        if code.len() != 3 || !code.chars().all(|letter| letter.is_ascii_alphabetic()) {
            return Err(MoneyError::NotACurrency {
                currency: code.to_owned(),
            });
        }

        Ok(Self(code.to_ascii_uppercase()))
    }

    pub fn code(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// whole units: a flea market doesn't price in fils
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Price {
    amount: u64,
    currency: Currency,
}

impl Price {
    pub fn new(amount: u64, currency: Currency) -> Self {
        Self { amount, currency }
    }

    // a decimal written as text, as an order's budget states it: "55000.00"
    pub fn parse(amount: &str, currency: &str) -> Result<Self, MoneyError> {
        let currency = Currency::new(currency)?;
        let not_an_amount = || MoneyError::NotAnAmount {
            amount: amount.to_owned(),
        };

        let (whole, fraction) = amount.trim().split_once('.').unwrap_or((amount.trim(), "0"));

        if !fraction.chars().all(|digit| digit.is_ascii_digit()) {
            return Err(not_an_amount());
        }

        let whole = whole.parse::<u64>().map_err(|_| not_an_amount())?;

        Ok(Self::new(whole, currency))
    }

    pub fn amount(&self) -> u64 {
        self.amount
    }

    pub fn currency(&self) -> &Currency {
        &self.currency
    }
}

impl fmt::Display for Price {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.amount.to_string();
        let mut grouped = String::new();

        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                grouped.push(',');
            }

            grouped.push(digit);
        }

        write!(f, "{grouped} {}", self.currency)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_reads_as_whole_units_of_its_currency() {
        let price = Price::parse("55000.00", "aed").unwrap();

        assert_eq!(price, Price::new(55000, Currency::new("AED").unwrap()));
        assert_eq!(price.to_string(), "55,000 AED");
        assert_eq!(Price::parse("450", "AED").unwrap().to_string(), "450 AED");
    }

    #[test]
    fn a_budget_that_is_not_money_names_what_it_says() {
        assert_eq!(
            Price::parse("a lot", "AED"),
            Err(MoneyError::NotAnAmount {
                amount: "a lot".to_owned()
            })
        );
        assert_eq!(
            Price::parse("500", "dirhams"),
            Err(MoneyError::NotACurrency {
                currency: "dirhams".to_owned()
            })
        );
    }
}
