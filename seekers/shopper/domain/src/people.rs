use std::fmt;

// a Telegram account's id, which is also the id of its private chat with the bot
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TelegramId(i64);

impl TelegramId {
    pub fn new(id: i64) -> Self {
        Self(id)
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

impl fmt::Display for TelegramId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// someone the shopper serves, in their private chat with the bot
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    name: String,
    telegram: TelegramId,
}

impl Person {
    pub fn new(name: &str, telegram: TelegramId) -> Self {
        Self {
            name: name.to_owned(),
            telegram,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn telegram(&self) -> TelegramId {
        self.telegram
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PeopleError {
    #[error("no one to serve")]
    NoOne,
    // named by their names alone: a person's Telegram id stays out of the logs
    #[error("{first} and {second} are listed with the same Telegram id")]
    SameTelegram { first: String, second: String },
}

// the few people the shopper serves; anyone else who writes is a stranger
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct People {
    persons: Vec<Person>,
}

impl People {
    pub fn new(persons: Vec<Person>) -> Result<Self, PeopleError> {
        if persons.is_empty() {
            return Err(PeopleError::NoOne);
        }

        for (index, person) in persons.iter().enumerate() {
            let listed_before =
                persons[..index].iter().find(|before| before.telegram == person.telegram);

            if let Some(before) = listed_before {
                return Err(PeopleError::SameTelegram {
                    first: before.name.clone(),
                    second: person.name.clone(),
                });
            }
        }

        Ok(Self { persons })
    }

    pub fn all(&self) -> &[Person] {
        &self.persons
    }

    pub fn find(&self, telegram: TelegramId) -> Option<&Person> {
        self.persons.iter().find(|person| person.telegram == telegram)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_telegram_id_listed_twice_is_refused_by_the_names_it_is_listed_under() {
        let refused = People::new(vec![
            Person::new("John Doe", TelegramId::new(100)),
            Person::new("Jane Roe", TelegramId::new(200)),
            Person::new("Johnny", TelegramId::new(100)),
        ]);

        assert_eq!(
            refused,
            Err(PeopleError::SameTelegram {
                first: "John Doe".to_owned(),
                second: "Johnny".to_owned(),
            })
        );
        assert_eq!(People::new(Vec::new()), Err(PeopleError::NoOne));
    }
}
