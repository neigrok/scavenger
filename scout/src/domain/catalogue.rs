use std::collections::{BTreeMap, HashMap};

use counterparty::placing::findings::Finding;
use order_content::offer::OfferSheet;

use crate::domain::batch::{Batch, Write};
use crate::domain::item::{Item, ItemKey, Telling};
use crate::domain::numbers::{ItemNumber, OrderNumber, TellingNumber};

// the items some findings are about, as they stand, and the numbers the next ones get
pub struct Catalogue {
    items: HashMap<ItemKey, Item>,
    last_item: ItemNumber,
    last_telling: TellingNumber,
}

impl Catalogue {
    pub fn new(items: Vec<Item>, last_item: ItemNumber, last_telling: TellingNumber) -> Self {
        Self {
            items: items.into_iter().map(|item| (item.key().clone(), item)).collect(),
            last_item,
            last_telling,
        }
    }

    // takes an order's findings in turn: an ad unknown is a new item, one that says something else is told anew, and
    // one that says the same was only shown again
    pub fn receive(self, order: OrderNumber, findings: Vec<(Finding, OfferSheet)>) -> Batch {
        let mut items = self.items;
        let mut last_item = self.last_item;
        let mut last_telling = self.last_telling;
        let mut touched = BTreeMap::new();
        let mut told_anew = Vec::new();

        for (finding, listed) in findings {
            let key = ItemKey::new(&finding);
            let told = Telling::new(last_telling.next(), &finding, listed);

            let item = match items.remove(&key) {
                None => {
                    last_item = last_item.next();
                    last_telling = told.number();
                    told_anew.push((last_item, told.clone()));

                    Item::new(last_item, key.clone(), told)
                }
                Some(item) if told.changes_since(item.latest()).is_empty() => {
                    item.shown_again(told.observed_at())
                }
                Some(item) => {
                    last_telling = told.number();
                    told_anew.push((item.number(), told.clone()));

                    item.told_anew(told)
                }
            };

            touched.insert(item.number(), key.clone());
            items.insert(key, item);
        }

        let mut batch = Batch::new();
        for key in touched.values() {
            let item = items[key].clone();
            let number = item.number();

            batch.write(match item.version() {
                0 => Write::NewItem(item),
                _ => Write::ChangedItem(item),
            });
            batch.write(Write::OrderItem {
                order,
                item: number,
            });
        }
        for (item, told) in told_anew {
            batch.write(Write::NewTelling { item, told });
        }

        batch
    }
}
