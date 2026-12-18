// the operator's answers while the counterparty signs its Telegram account in, checked before they reach Telegram

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SignInError {
    #[error("\"{answer}\" is neither \"qr\" nor \"phone\"")]
    UnknownRoad { answer: String },
    #[error("a phone number is a + and 7 to 15 digits; the answer had {digits} digits")]
    NotAPhone { digits: usize },
    #[error("a login code is 5 or 6 digits; the answer had {digits}")]
    NotACode { digits: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    // scan a code with a phone already signed in
    Qr,
    // a code sent to the account's phone
    Phone,
}

impl Road {
    pub fn new(answer: &str) -> Result<Self, SignInError> {
        match answer.trim().to_lowercase().as_str() {
            "qr" => Ok(Road::Qr),
            "phone" => Ok(Road::Phone),
            other => Err(SignInError::UnknownRoad {
                answer: other.to_owned(),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneNumber(String);

impl PhoneNumber {
    pub fn new(answer: &str) -> Result<Self, SignInError> {
        let digits = answer.chars().filter(char::is_ascii_digit).collect::<String>();

        if !(7..=15).contains(&digits.len()) {
            return Err(SignInError::NotAPhone {
                digits: digits.len(),
            });
        }

        Ok(Self(format!("+{digits}")))
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

// Telegram voids a code that is sent on through Telegram as it came, so the operator writes it apart: "1 2 3 4 5"
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginCode(String);

impl LoginCode {
    pub fn new(answer: &str) -> Result<Self, SignInError> {
        let digits = answer.chars().filter(char::is_ascii_digit).collect::<String>();

        if !(5..=6).contains(&digits.len()) {
            return Err(SignInError::NotACode {
                digits: digits.len(),
            });
        }

        Ok(Self(digits))
    }

    pub fn value(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_written_apart_is_read_whole() {
        assert_eq!(LoginCode::new("1 2-3 4 5").unwrap().value(), "12345");
        assert_eq!(
            LoginCode::new("1 2 3"),
            Err(SignInError::NotACode { digits: 3 })
        );
    }

    #[test]
    fn a_phone_is_its_digits_after_a_plus() {
        assert_eq!(
            PhoneNumber::new("+971 50 123 4567").unwrap().value(),
            "+971501234567"
        );
        assert_eq!(Road::new(" QR "), Ok(Road::Qr));
    }
}
