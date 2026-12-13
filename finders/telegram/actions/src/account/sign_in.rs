use operator::{Operator, OperatorError, Question};
use telegram_domain::sign_in::{LoginCode, PhoneNumber, Road};
use tracing::info;

use crate::telegram::{Step, Telegram, TelegramError};

// a scanned code tells Telegram nothing new after a few: the operator is asked how to sign in again
const CODES_SHOWN: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error(transparent)]
    Telegram(#[from] TelegramError),
    #[error("the operator can't be asked: {0}")]
    Operator(#[from] OperatorError),
}

// signs the account in through the operator's chat with the bot, whatever it takes
pub struct SignIn<'a> {
    telegram: &'a dyn Telegram,
    operator: &'a dyn Operator,
}

impl<'a> SignIn<'a> {
    pub fn new(telegram: &'a dyn Telegram, operator: &'a dyn Operator) -> Self {
        Self { telegram, operator }
    }

    pub async fn run(&self) -> Result<(), SignInError> {
        if self.telegram.signed_in_as().await?.is_some() {
            return Ok(());
        }

        loop {
            let answer = self
                .operator
                .ask(&Question::new("The finder's Telegram account is signed out. How should it sign in: \"qr\" to scan a code, or \"phone\" for a code sent to the account?"))
                .await?;

            let step = match Road::new(&answer) {
                Ok(Road::Qr) => self.scan().await?,
                Ok(Road::Phone) => self.phone().await?,
                Err(error) => {
                    self.operator.tell(&error.to_string()).await?;
                    continue;
                }
            };

            match step {
                Step::SignedIn => {}
                Step::PasswordNeeded { hint } => self.password(hint.as_deref()).await?,
                Step::Expired => {
                    self.operator
                        .tell(&format!("No code was scanned in {CODES_SHOWN} tries."))
                        .await?;
                    continue;
                }
            }

            let Some(name) = self.telegram.signed_in_as().await? else {
                return Err(TelegramError::SignInRefused {
                    reason: "Telegram took the sign-in, then didn't know the account".to_owned(),
                }
                .into());
            };

            info!(account = name, "the account is signed in");
            self.operator
                .tell(&format!(
                    "Signed in as {name}. The finder is watching its chats."
                ))
                .await?;

            return Ok(());
        }
    }

    async fn scan(&self) -> Result<Step, SignInError> {
        for _ in 0..CODES_SHOWN {
            let login = self.telegram.qr_login().await?;

            self.operator
                .show_code(
                    login.link(),
                    "Scan it in Telegram on a phone signed in to the finder's account: Settings → Devices → Link Desktop Device.",
                )
                .await?;

            match self.telegram.await_scan(&login).await? {
                Step::Expired => continue,
                step @ (Step::SignedIn | Step::PasswordNeeded { .. }) => return Ok(step),
            }
        }

        Ok(Step::Expired)
    }

    async fn phone(&self) -> Result<Step, SignInError> {
        let phone = loop {
            let answer = self
                .operator
                .ask(&Question::new(
                    "The account's phone number, with its country code?",
                ))
                .await?;

            match PhoneNumber::new(&answer) {
                Ok(phone) => break phone,
                Err(error) => self.operator.tell(&error.to_string()).await?,
            }
        };

        self.telegram.send_code(&phone).await?;

        loop {
            // Telegram voids a code it sees sent on as it came
            let question = Question::new(
                "Telegram sent the account a login code. Send it here with spaces between the digits, like 1 2 3 4 5.",
            )
            .secret();
            let answer = self.operator.ask(&question).await?;

            let code = match LoginCode::new(&answer) {
                Ok(code) => code,
                Err(error) => {
                    self.operator.tell(&error.to_string()).await?;
                    continue;
                }
            };

            match self.telegram.enter_code(&code).await {
                Ok(step) => return Ok(step),
                Err(TelegramError::SignInRefused { reason }) => {
                    self.operator.tell(&format!("Telegram refused the code: {reason}")).await?;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    async fn password(&self, hint: Option<&str>) -> Result<(), SignInError> {
        let question = match hint {
            Some(hint) => {
                format!("The account's two-step verification password? Its hint is \"{hint}\".")
            }
            None => "The account's two-step verification password?".to_owned(),
        };

        loop {
            let password = self.operator.ask(&Question::new(&question).secret()).await?;

            match self.telegram.enter_password(password.trim()).await {
                Ok(()) => return Ok(()),
                Err(TelegramError::SignInRefused { reason }) => {
                    self.operator.tell(&format!("Telegram refused the password: {reason}")).await?;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use operator::testing::FakeOperator;

    use super::*;
    use crate::testing::FakeTelegram;

    #[tokio::test]
    async fn a_phone_sign_in_reads_a_code_written_apart_and_asks_for_the_password_in_secret() {
        let telegram = FakeTelegram::signed_out();
        let operator =
            FakeOperator::answering(&["phone", "+971 50 000 0000", "1 2 3 4 5", "Big secret"]);

        *telegram.password_hint.lock().await = Some("the usual".to_owned());

        SignIn::new(&telegram, &operator).run().await.unwrap();

        let asked = operator
            .asked
            .lock()
            .await
            .iter()
            .map(|question| question.is_secret())
            .collect::<Vec<_>>();

        assert_eq!(asked, [false, false, true, true]);
        assert_eq!(*telegram.codes.lock().await, ["12345"]);
        assert_eq!(*telegram.passwords.lock().await, ["Big secret"]);
        assert_eq!(
            operator.told.lock().await.last().map(String::as_str),
            Some("Signed in as John Doe (@johndoe). The finder is watching its chats.")
        );
    }

    #[tokio::test]
    async fn an_unscanned_code_is_shown_anew_until_the_operator_is_asked_again() {
        let telegram = FakeTelegram::signed_out();
        let operator = FakeOperator::answering(&["qr", "qr"]);

        *telegram.scans.lock().await =
            std::iter::repeat_n(Step::Expired, CODES_SHOWN).chain([Step::SignedIn]).collect();

        SignIn::new(&telegram, &operator).run().await.unwrap();

        assert_eq!(operator.codes.lock().await.len(), CODES_SHOWN + 1);
        assert_eq!(operator.asked.lock().await.len(), 2);
    }

    #[tokio::test]
    async fn a_signed_in_account_asks_nothing() {
        let telegram = FakeTelegram::new();
        let operator = FakeOperator::answering(&[]);

        SignIn::new(&telegram, &operator).run().await.unwrap();

        assert!(operator.told.lock().await.is_empty());
    }
}
