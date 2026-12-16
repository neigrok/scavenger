use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PriceError {
    #[error("`{amount}` isn't an amount")]
    NotAnAmount { amount: String },
    #[error("Amazon.ae prices in AED, not in {currency}")]
    NotInAed { currency: String },
}

// a price in dirhams, to the fils, as Amazon states every price
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Aed {
    fils: u64,
}

impl Aed {
    pub fn new(dirhams: u64, fils: u64) -> Self {
        Self {
            fils: dirhams.saturating_mul(100).saturating_add(fils),
        }
    }

    // a decimal written as text, as an order's budget states it: "1299.00". Anything finer than a fils is
    // dropped
    pub fn parse(amount: &str, currency: &str) -> Result<Self, PriceError> {
        if !currency.eq_ignore_ascii_case("AED") {
            return Err(PriceError::NotInAed {
                currency: currency.to_owned(),
            });
        }

        let not_an_amount = || PriceError::NotAnAmount {
            amount: amount.to_owned(),
        };

        let (dirhams, fraction) = amount.split_once('.').unwrap_or((amount, ""));

        if !dirhams.chars().chain(fraction.chars()).all(|digit| digit.is_ascii_digit()) {
            return Err(not_an_amount());
        }

        let fils = fraction.chars().chain("00".chars()).take(2).collect::<String>();
        let dirhams = dirhams.parse::<u64>().map_err(|_| not_an_amount())?;
        let fils = fils.parse::<u64>().map_err(|_| not_an_amount())?;

        Ok(Self::new(dirhams, fils))
    }

    // the decimal it parses from: "1299.00"
    pub fn amount(self) -> String {
        format!("{}.{:02}", self.fils / 100, self.fils % 100)
    }

    // the same amount in fils, as Amazon's price filter states it
    pub fn fils(self) -> u64 {
        self.fils
    }

    // clearly cheaper, by a twentieth at least: a shop moves its prices by a little all day, which is no news
    pub fn undercuts(self, other: Aed) -> bool {
        self.fils.saturating_mul(20) <= other.fils.saturating_mul(19)
    }
}

// 1,299 AED, or 49.95 AED
impl fmt::Display for Aed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = (self.fils / 100).to_string();
        let dirhams = digits
            .as_bytes()
            .rchunks(3)
            .rev()
            .map(|group| String::from_utf8_lossy(group).into_owned())
            .collect::<Vec<_>>()
            .join(",");

        match self.fils % 100 {
            0 => write!(f, "{dirhams} AED"),
            fils => write!(f, "{dirhams}.{fils:02} AED"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_reads_to_the_fils_and_is_written_back() {
        let prices = ["1299.00", "49.95", "49.9", "0.5", "1250000", "49.999"]
            .map(|amount| Aed::parse(amount, "aed").unwrap());

        assert_eq!(
            prices.map(|price| price.to_string()),
            [
                "1,299 AED",
                "49.95 AED",
                "49.90 AED",
                "0.50 AED",
                "1,250,000 AED",
                "49.99 AED"
            ]
        );
        assert_eq!(
            prices.map(Aed::amount),
            ["1299.00", "49.95", "49.90", "0.50", "1250000.00", "49.99"]
        );
        assert_eq!(Aed::new(199, 50).fils(), 19950);
    }

    #[test]
    fn what_is_no_amount_in_aed_is_an_error_that_quotes_it() {
        let errors = [
            ("a hundred", "AED"),
            ("1,299.00", "AED"),
            ("-5", "AED"),
            ("", "AED"),
            ("100.00", "USD"),
        ]
        .map(|(amount, currency)| Aed::parse(amount, currency).unwrap_err().to_string());

        assert_eq!(
            errors,
            [
                "`a hundred` isn't an amount",
                "`1,299.00` isn't an amount",
                "`-5` isn't an amount",
                "`` isn't an amount",
                "Amazon.ae prices in AED, not in USD"
            ]
        );
    }
}
