use std::fmt;

use time::UtcOffset;
use time::macros::offset;

// the people are in Dubai
pub const LOCAL_TIME: UtcOffset = offset!(+4);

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

// whether the shopper serves someone: whoever is listed in its config is let in, anyone else asks the owner first
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Asked,
    LetIn,
    TurnedAway,
}

// the owner's answer to someone who asked to be let in, as the words of its button
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    LetIn,
    TurnAway,
}

impl Verdict {
    pub fn all() -> [Verdict; 2] {
        [Verdict::LetIn, Verdict::TurnAway]
    }

    pub fn words(self) -> &'static str {
        match self {
            Verdict::LetIn => "Let in",
            Verdict::TurnAway => "Turn away",
        }
    }

    pub fn parsed(words: &str) -> Option<Self> {
        Self::all().into_iter().find(|verdict| verdict.words() == words)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AccessError {
    // named by their name alone: a person's Telegram id stays out of the logs
    #[error("{name} asked nothing to be judged on: they are {access:?}")]
    NotAsked { name: String, access: Access },
}

// someone who wrote to the shopper, in their private chat with the bot
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    telegram: TelegramId,
    name: String,
    username: Option<String>,
    access: Access,
    // the words they came with, shown to the owner when they asked to be let in
    greeting: Option<String>,
    version: u32,
}

impl Person {
    // someone listed in the config, so let in
    pub fn new(name: &str, telegram: TelegramId) -> Self {
        Self {
            telegram,
            name: name.to_owned(),
            username: None,
            access: Access::LetIn,
            greeting: None,
            version: 1,
        }
    }

    // someone off the list, who waits for the owner to let them in
    pub fn asking(
        telegram: TelegramId,
        name: &str,
        username: Option<&str>,
        greeting: Option<&str>,
    ) -> Self {
        Self {
            telegram,
            name: name.to_owned(),
            username: username.map(str::to_owned),
            access: Access::Asked,
            greeting: greeting.map(str::to_owned),
            version: 1,
        }
    }

    pub fn restored(
        telegram: TelegramId,
        name: &str,
        username: Option<&str>,
        access: Access,
        greeting: Option<&str>,
        version: u32,
    ) -> Self {
        Self {
            telegram,
            name: name.to_owned(),
            username: username.map(str::to_owned),
            access,
            greeting: greeting.map(str::to_owned),
            version,
        }
    }

    pub fn telegram(&self) -> TelegramId {
        self.telegram
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    pub fn access(&self) -> Access {
        self.access
    }

    pub fn greeting(&self) -> Option<&str> {
        self.greeting.as_deref()
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    // listed in the config, they are let in whatever the owner said before, under the name it lists them by
    pub fn listed(self, name: &str) -> Self {
        Self {
            name: name.to_owned(),
            access: Access::LetIn,
            version: self.version + 1,
            ..self
        }
    }

    // only someone who asked is judged, and once
    pub fn judged(self, verdict: Verdict) -> Result<Self, AccessError> {
        if self.access != Access::Asked {
            return Err(AccessError::NotAsked {
                name: self.name,
                access: self.access,
            });
        }

        let access = match verdict {
            Verdict::LetIn => Access::LetIn,
            Verdict::TurnAway => Access::TurnedAway,
        };

        Ok(Self {
            access,
            version: self.version + 1,
            ..self
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PeopleError {
    // named by their names alone: a person's Telegram id stays out of the logs
    #[error("{first} and {second} are listed with the same Telegram id")]
    SameTelegram { first: String, second: String },
}

// the people listed in the config, let in whatever the owner said
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct People {
    persons: Vec<Person>,
}

impl People {
    pub fn new(persons: Vec<Person>) -> Result<Self, PeopleError> {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn someone_who_asked_is_judged_once_and_a_listing_lets_them_in_whatever_was_said() {
        let asking = Person::asking(
            TelegramId::new(300),
            "Jane Roe",
            Some("janeroe"),
            Some("Hello"),
        );

        let turned_away = asking.clone().judged(Verdict::TurnAway).unwrap();
        let judged_again = turned_away.clone().judged(Verdict::LetIn);
        let listed = turned_away.clone().listed("Jane");

        assert_eq!(
            (turned_away.access(), turned_away.version()),
            (Access::TurnedAway, 2)
        );
        assert_eq!(
            judged_again,
            Err(AccessError::NotAsked {
                name: "Jane Roe".to_owned(),
                access: Access::TurnedAway,
            })
        );
        assert_eq!(
            (listed.name(), listed.access(), listed.version()),
            ("Jane", Access::LetIn, 3)
        );
        assert_eq!(Verdict::parsed("Let in"), Some(Verdict::LetIn));
        assert_eq!(Verdict::parsed("Maybe"), None);
    }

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
    }
}
