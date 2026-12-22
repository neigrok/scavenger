use shopper_domain::people::Person;

use crate::owner::{Owner, OwnerError};
use crate::repositories::{PersonRepository, StoreError};

// asks the owner about everyone who still waits for them: a question the owner has already stays as it is, and one lost
// with its answer is asked again
pub struct AskAboutWaiting<'a> {
    people: &'a dyn PersonRepository,
    owner: &'a dyn Owner,
}

impl<'a> AskAboutWaiting<'a> {
    pub fn new(people: &'a dyn PersonRepository, owner: &'a dyn Owner) -> Self {
        Self { people, owner }
    }

    // each one who waits, with whether the owner could be asked about them
    pub async fn run(&self) -> Result<Vec<(Person, Result<(), OwnerError>)>, StoreError> {
        let mut asked = Vec::new();
        for person in self.people.waiting().await? {
            let asking = self.owner.ask_to_let_in(&person).await;
            asked.push((person, asking));
        }

        Ok(asked)
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::batch::{Batch, Write};
    use shopper_domain::people::{TelegramId, Verdict};

    use super::*;
    use crate::repositories::Batches;
    use crate::testing::{FakeErrands, FakeOwner};

    #[tokio::test]
    async fn the_owner_is_asked_about_those_who_wait_and_no_one_judged_or_listed() {
        let store = FakeErrands::new();
        let owner = FakeOwner::new();
        let waiting = Person::asking(TelegramId::new(300), "Jane Roe", None, Some("Hello"));
        let turned_away = Person::asking(TelegramId::new(400), "Richard Roe", None, None);
        let mut kept = Batch::new();
        kept.write(Write::NewPerson(Person::new(
            "John Doe",
            TelegramId::new(100),
        )));
        kept.write(Write::NewPerson(waiting.clone()));
        kept.write(Write::NewPerson(
            turned_away.judged(Verdict::TurnAway).unwrap(),
        ));
        store.commit(&kept).await.unwrap();

        let asked = AskAboutWaiting::new(&store, &owner).run().await.unwrap();

        assert_eq!(asked, [(waiting.clone(), Ok(()))]);
        assert_eq!(owner.asked().await, [waiting]);
    }
}
