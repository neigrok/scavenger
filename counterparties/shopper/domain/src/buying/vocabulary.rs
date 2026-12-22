use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::buying::dossier::Dossier;
use crate::buying::value::{Number, Value, Variable};

// what the offers say of one variable: how many of them say it, and what
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    variable: Variable,
    offers: usize,
    // the smallest, the middle and the largest of its figures
    figures: Option<[Number; 3]>,
    // the values it takes otherwise, the commonest first, and how many offers take each
    values: Vec<(Value, usize)>,
}

impl Said {
    // a variable with more values than this is told by its commonest
    const MOST_VALUES: usize = 12;

    fn new(variable: &Variable, said: &[&Value]) -> Self {
        let mut figures = said.iter().filter_map(|value| value.as_number()).collect::<Vec<_>>();
        figures.sort();
        let figures = match figures.as_slice() {
            [] => None,
            [least, ..] => {
                let middle = figures[figures.len() / 2];
                let most = figures[figures.len() - 1];

                Some([*least, middle, most])
            }
        };

        let mut counts = BTreeMap::<&Value, usize>::new();
        for value in said.iter().filter(|value| value.as_number().is_none()) {
            *counts.entry(value).or_default() += 1;
        }
        let mut values =
            counts.into_iter().map(|(value, count)| (value.clone(), count)).collect::<Vec<_>>();
        values.sort_by_key(|(_, count)| Reverse(*count));

        Self {
            variable: variable.clone(),
            offers: said.len(),
            figures,
            values,
        }
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn offers(&self) -> usize {
        self.offers
    }

    pub fn words(&self) -> String {
        let figures =
            self.figures.map(|[least, middle, most]| format!("{least} to {most}, middle {middle}"));
        let more = self.values.len().saturating_sub(Self::MOST_VALUES);
        let values = self.values.iter().take(Self::MOST_VALUES);
        let values = values
            .map(|(value, count)| format!("{value} ×{count}"))
            .chain((more > 0).then(|| format!("{more} more")));

        let said = figures.into_iter().chain(values).collect::<Vec<_>>().join(", ");
        format!("{} ({}): {said}", self.variable, self.offers)
    }
}

// every variable that anyone says of a purchase's offers, the most often said first: what criteria can be written in
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vocabulary {
    said: Vec<Said>,
}

impl Vocabulary {
    pub fn new(dossiers: &[Dossier]) -> Self {
        let mut by_variable = BTreeMap::<&Variable, Vec<&Value>>::new();
        for (variable, known) in dossiers.iter().flat_map(Dossier::known) {
            by_variable.entry(variable).or_default().push(known.value());
        }

        let said = by_variable.iter().map(|(variable, values)| Said::new(variable, values));
        let mut said = said.collect::<Vec<_>>();
        said.sort_by_key(|said| Reverse(said.offers));

        Self { said }
    }

    pub fn said(&self) -> &[Said] {
        &self.said
    }

    // how many offers say it
    pub fn offers_saying(&self, variable: &Variable) -> usize {
        self.said.iter().find(|said| said.variable() == variable).map_or(0, Said::offers)
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::buying::offer::{Currency, Offer};
    use crate::listing::{FindingPlace, ItemId, Listing, ListingNumber};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    #[test]
    fn each_variable_is_told_with_how_many_say_it_its_range_and_its_commonest_values() {
        let dossiers = [
            (1, 100.0, "White"),
            (2, 300.0, "White"),
            (3, 200.0, "Black"),
        ]
        .map(|(number, km, colour)| {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
            let shop = CounterpartyId::new("big-shop");
            let attributes = BTreeMap::from([
                (Variable::new("km"), Value::number(km)),
                (Variable::new("colour"), Value::text(colour)),
            ]);
            let listing = Listing::new(
                TaskId::new(Uuid::from_u128(2)),
                ListingNumber::new(number),
                ItemId::found(&shop, None, place),
                shop,
                place,
                "Big car",
                None,
            )
            .with_offer(Offer::new(None, attributes));

            Dossier::new(&listing, &[], None, &Currency::new("AED"))
        });

        let vocabulary = Vocabulary::new(&dossiers);

        let words = vocabulary.said().iter().map(Said::words).collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                "colour (3): White ×2, Black ×1",
                "km (3): 100 to 300, middle 200",
            ]
        );
        assert_eq!(vocabulary.offers_saying(&Variable::new("doors")), 0);
    }
}
