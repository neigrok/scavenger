use order_content::offer::OfferValue;
use serde_json::{Value, json};

use crate::actions::read_items::{ItemRead, ItemsRead, Reading};
use crate::answers::answer::Answer;
use crate::answers::orders::OrderView;
use crate::answers::wording::{grouped, listed_json, listed_value, one_line, written_time};
use crate::domain::item::{Change, Item, News};

pub struct ItemView<'a> {
    item: &'a Item,
}

impl<'a> ItemView<'a> {
    pub fn new(item: &'a Item) -> Self {
        Self { item }
    }

    fn listed(&self, name: &str) -> Option<&'a OfferValue> {
        self.item.latest().listed().attributes().get(name)
    }

    pub fn line(&self) -> String {
        let item = self.item;
        let news = match item.news() {
            News::New => "new".to_owned(),
            News::Changed(changes) => {
                let changes = changes.iter().map(Self::change).collect::<Vec<_>>();

                format!("changed ({})", changes.join("; "))
            }
            News::Seen => "seen".to_owned(),
        };
        let mut said = vec![format!("\"{}\"", one_line(item.latest().title()))];

        if item.key().is_ad() {
            if item.latest().price().is_none() {
                said.push("price unknown".to_owned());
            }

            let year = self.listed("year");
            said.extend(year.map(listed_value));
            match self.listed("km") {
                Some(km) => said.push(format!("{} km", grouped(&listed_value(km)))),
                // only what has a year is driven
                None if year.is_some() => said.push("km unknown".to_owned()),
                None => {}
            }
            said.extend(
                ["location", "seller_type"]
                    .map(|name| self.listed(name))
                    .into_iter()
                    .flatten()
                    .map(listed_value),
            );
        }
        said.push(item.key().source().to_owned());

        format!("{} {news} {}", item.number(), said.join(" · "))
    }

    pub fn change(change: &Change) -> String {
        let said = |value: &Option<String>| match value {
            Some(value) => one_line(value),
            None => "not said".to_owned(),
        };

        format!(
            "{} {} -> {}",
            change.name,
            said(&change.was),
            said(&change.now)
        )
    }

    // the same fields for every item, null where its source doesn't say
    pub fn json(&self) -> Value {
        let item = self.item;
        let (news, changes) = match item.news() {
            News::New => ("new", Vec::new()),
            News::Changed(changes) => ("changed", changes),
            News::Seen => ("seen", Vec::new()),
        };
        let changes = changes
            .iter()
            .map(|change| json!({ "name": change.name, "was": change.was, "now": change.now }));

        json!({
            "id": item.number().to_string(),
            "news": news,
            "changes": changes.collect::<Vec<_>>(),
            "source": item.key().source(),
            "title": one_line(item.latest().title()),
            "url": item.latest().url(),
            "price": item.latest().price(),
            "year": listed_json(self.listed("year")),
            "km": listed_json(self.listed("km")),
            "location": listed_json(self.listed("location")),
            "seller_type": listed_json(self.listed("seller_type")),
            "last_shown_at": written_time(item.observed_at()),
            "orders": item.orders().iter().map(ToString::to_string).collect::<Vec<_>>(),
        })
    }

    // among others, an item says too why it isn't what was asked for
    fn line_among(read: &ItemRead) -> String {
        let line = ItemView::new(&read.item).line();

        match read.misfits.as_slice() {
            [] => line,
            misfits => format!("{line} · DOESN'T FIT: {}", misfits.join("; ")),
        }
    }

    fn json_among(read: &ItemRead) -> Value {
        let mut item = ItemView::new(&read.item).json();
        item["misfits"] = json!(read.misfits);

        item
    }
}

pub fn told_items(read: &ItemsRead) -> Answer {
    let misfits = read.items.iter().filter(|read| !read.misfits.is_empty()).count();
    let orders =
        read.orders.iter().map(|order| OrderView::new(order, read.read_at)).collect::<Vec<_>>();
    let is_all_in = read.trouble.is_none() && read.orders.iter().all(|order| order.is_in());
    let cursor = read.cursor.filter(|_| !read.items.is_empty());

    let count = match (read.reading, read.items.len()) {
        _ if read.orders.is_empty() => {
            "no orders yet, so nobody looked; place one with `scout search`".to_owned()
        }
        (Reading::Unseen, 0) => "nothing new".to_owned(),
        (Reading::Unseen, 1) => "1 item you haven't confirmed as seen:".to_owned(),
        (Reading::Unseen, count) => format!("{count} items you haven't confirmed as seen:"),
        (Reading::Everything, 0) => "nothing found".to_owned(),
        (Reading::Everything, 1) => "1 item:".to_owned(),
        (Reading::Everything, count) => format!("{count} items:"),
    };
    let count = match is_all_in || read.orders.is_empty() {
        true => count,
        false => format!("SO FAR, WHILE NOT ALL HAVE LOOKED: {count}"),
    };

    let misfits = (misfits > 0).then(|| {
        format!(
            "(fit what you asked: {}; listed last, as they don't: {misfits})",
            read.items.len() - misfits
        )
    });

    let opening = OrderView::trouble(read.trouble.as_ref())
        .into_iter()
        .chain(orders.iter().flat_map(OrderView::lines))
        .chain([count])
        .chain(misfits);
    let closing = cursor.map(|cursor| format!("once you have read them all: scout seen {cursor}"));
    let name = match (read.reading, read.cursor) {
        (Reading::Unseen, Some(cursor)) => format!("new-{cursor}"),
        (Reading::Unseen, None) => "new".to_owned(),
        (Reading::Everything, _) => "list".to_owned(),
    };

    Answer::new(&name, "items")
        .with_opening(opening.collect())
        .with_body(read.items.iter().map(ItemView::line_among).collect())
        .with_closing(closing.into_iter().collect())
        .with_fact(
            "not_checked_now",
            json!(read.trouble.as_ref().map(ToString::to_string)),
        )
        .with_fact("all_looked", json!(is_all_in && !read.orders.is_empty()))
        .with_fact("read_at", written_time(read.read_at))
        .with_fact("orders", orders.iter().map(OrderView::json).collect())
        .with_fact("count", json!(read.items.len()))
        .with_fact(
            "items",
            read.items.iter().map(ItemView::json_among).collect(),
        )
        .with_fact("cursor", json!(cursor.map(|cursor| cursor.to_string())))
}
