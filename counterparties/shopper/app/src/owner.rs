use async_trait::async_trait;
use operator::{Operator, Question};
use shopper_actions::owner::{Owner, OwnerError};
use shopper_domain::people::{Person, TelegramId, Verdict};

// the question whether to let someone in, known to maintenance by the person it is about
pub struct AccessKey(TelegramId);

impl AccessKey {
    const PREFIX: &str = "access-";

    pub fn new(person: TelegramId) -> Self {
        Self(person)
    }

    pub fn parsed(key: &str) -> Option<Self> {
        let person = key.strip_prefix(Self::PREFIX)?.parse().ok()?;

        Some(Self(TelegramId::new(person)))
    }

    pub fn person(&self) -> TelegramId {
        self.0
    }

    pub fn text(&self) -> String {
        format!("{}{}", Self::PREFIX, self.0)
    }
}

// the owner as the operator of the maintenance bot, asked with a button for each verdict
pub struct OperatorOwner<'a> {
    operator: &'a dyn Operator,
}

impl<'a> OperatorOwner<'a> {
    // what someone came with is shown up to this many characters
    const GREETING: usize = 500;

    pub fn new(operator: &'a dyn Operator) -> Self {
        Self { operator }
    }
}

#[async_trait]
impl Owner for OperatorOwner<'_> {
    async fn ask_to_let_in(&self, person: &Person) -> Result<(), OwnerError> {
        let who = match person.username() {
            Some(username) => format!("{} (@{username})", person.name()),
            None => person.name().to_owned(),
        };
        let wrote = match person.greeting() {
            Some(words) if words.chars().count() > Self::GREETING => {
                let opening = words.chars().take(Self::GREETING).collect::<String>();
                format!("They wrote: “{opening}…”")
            }
            Some(words) => format!("They wrote: “{words}”"),
            None => "They wrote no words.".to_owned(),
        };
        let choices = Verdict::all().map(Verdict::words);
        let question = Question::new(&format!("{who} asks to use the shopper. {wrote}"))
            .with_choices(&choices);

        let key = AccessKey::new(person.telegram());
        let asked = self.operator.put(&key.text(), &question).await;

        asked.map_err(|error| OwnerError::new(&error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use operator::testing::FakeOperator;

    use super::*;

    #[tokio::test]
    async fn the_owner_is_asked_by_a_key_that_names_the_person_with_who_they_are_and_what_they_wrote()
     {
        let operator = FakeOperator::default();
        let jane = Person::asking(
            TelegramId::new(300),
            "Jane Roe",
            Some("janeroe"),
            Some("A red bike"),
        );

        OperatorOwner::new(&operator).ask_to_let_in(&jane).await.unwrap();

        let put = operator.put.lock().await.clone();
        let asked =
            Question::new("Jane Roe (@janeroe) asks to use the shopper. They wrote: “A red bike”")
                .with_choices(&["Let in", "Turn away"]);
        assert_eq!(put, [("access-300".to_owned(), asked)]);
        assert_eq!(
            AccessKey::parsed("access-300").map(|key| key.person()),
            Some(TelegramId::new(300))
        );
        assert_eq!(AccessKey::parsed("asked-300").map(|key| key.person()), None);
    }
}
