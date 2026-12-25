use shopper_domain::batch::{Batch, Write};
use shopper_domain::people::{Access, People, Person};

use crate::repositories::{Batches, CommitError, PersonRepository, StoreError};

// the people listed in the config are let in, whatever the owner said of them, and everyone let in is served
pub struct LetInListed<'a> {
    people: &'a dyn PersonRepository,
    batches: &'a dyn Batches,
}

impl<'a> LetInListed<'a> {
    pub fn new(people: &'a dyn PersonRepository, batches: &'a dyn Batches) -> Self {
        Self { people, batches }
    }

    pub async fn run(&self, listed: &People) -> Result<Vec<Person>, StoreError> {
        for person in listed.all() {
            loop {
                let write = match self.people.find(person.telegram()).await? {
                    None => Write::NewPerson(person.clone()),
                    Some(kept)
                        if kept.access() == Access::LetIn && kept.name() == person.name() =>
                    {
                        break;
                    }
                    Some(kept) => Write::ChangedPerson(kept.listed(person.name())),
                };

                let mut batch = Batch::new();
                batch.write(write);
                match self.batches.commit(&batch).await {
                    Ok(()) => break,
                    Err(CommitError::OutdatedPerson(_)) => continue,
                    Err(
                        CommitError::OutdatedSession(_)
                        | CommitError::OutdatedTask(_)
                        | CommitError::OutdatedSearch(_)
                        | CommitError::OutdatedWatch(_)
                        | CommitError::OutdatedPurchase(_)
                        | CommitError::OutdatedChoice(_)
                        | CommitError::OutdatedKind(_)
                        | CommitError::KeptMessage(_),
                    ) => {
                        unreachable!("a batch of a person holds no other entity")
                    }
                    Err(CommitError::Store(error)) => return Err(error),
                }
            }
        }

        self.people.let_in().await
    }
}

#[cfg(test)]
mod tests {
    use shopper_domain::people::{TelegramId, Verdict};

    use super::*;
    use crate::testing::FakeErrands;

    #[tokio::test]
    async fn the_listed_are_let_in_whatever_the_owner_said_and_served_with_whoever_the_owner_let_in()
     {
        let store = FakeErrands::new();
        let turned_away = Person::asking(TelegramId::new(200), "Jane Roe", None, Some("Hello"));
        let let_in = Person::asking(TelegramId::new(300), "Richard Roe", None, Some("Hi"));
        let mut kept = Batch::new();
        kept.write(Write::NewPerson(
            turned_away.clone().judged(Verdict::TurnAway).unwrap(),
        ));
        kept.write(Write::NewPerson(let_in.judged(Verdict::LetIn).unwrap()));
        kept.write(Write::NewPerson(Person::asking(
            TelegramId::new(400),
            "Baby Doe",
            None,
            None,
        )));
        store.commit(&kept).await.unwrap();

        let listed = People::new(vec![
            Person::new("John Doe", TelegramId::new(100)),
            Person::new("Jane", TelegramId::new(200)),
        ])
        .unwrap();
        let served = LetInListed::new(&store, &store).run(&listed).await.unwrap();
        let served_again = LetInListed::new(&store, &store).run(&listed).await.unwrap();

        let served =
            served.iter().map(|person| (person.name(), person.version())).collect::<Vec<_>>();
        assert_eq!(served, [("Jane", 3), ("John Doe", 1), ("Richard Roe", 2)]);
        assert_eq!(served_again.len(), 3);
    }
}
