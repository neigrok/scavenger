use std::collections::BTreeMap;

use shopper_domain::buying::condition::{Condition, Test};
use shopper_domain::buying::criteria::{
    Comparison, Concern, Criteria, Limit, PriceDriver, Scale, Score, Wish, YearlyCost,
};
use shopper_domain::buying::kind::{Kind, KindFact, KindName, Source};
use shopper_domain::buying::offer::{Currency, Money, Offer};
use shopper_domain::buying::value::{Number, Value, Variable};
use shopper_domain::listing::{FindingPlace, ItemId, Listing, ListingNumber};
use shopper_domain::search::{CounterpartyId, OrderId};
use shopper_domain::task::TaskId;
use uuid::Uuid;

pub fn task() -> TaskId {
    TaskId::new(Uuid::from_u128(1))
}

// the cars three searches found on 22 December 2026, in typed values alone, with what the benchmark made of each and
// which of them the shopper picked that day; and what is known of the models, most of it as the benchmark had it
pub struct Cars {
    listings: Vec<Listing>,
    kinds: Vec<Kind>,
    benchmark_ranks: BTreeMap<ListingNumber, u32>,
    benchmark_fair: BTreeMap<ListingNumber, f64>,
}

impl Cars {
    // columns the test reads, which are no attributes of a car
    const JUDGED: [&str; 3] = ["benchmark_rank", "benchmark_fair", "shopper_pick"];

    pub fn frozen() -> Self {
        let mut cars = Self {
            listings: Vec::new(),
            kinds: rows(include_str!("kinds.csv")).iter().map(kind).collect(),
            benchmark_ranks: BTreeMap::new(),
            benchmark_fair: BTreeMap::new(),
        };

        for row in rows(include_str!("cars.csv")) {
            let number = ListingNumber::new(row["number"].parse().unwrap());
            let source = CounterpartyId::new(row["source"]);
            let place =
                FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number.value()));

            if let Some(rank) = row.get("benchmark_rank") {
                cars.benchmark_ranks.insert(number, rank.parse().unwrap());
            }
            if let Some(fair) = row.get("benchmark_fair") {
                cars.benchmark_fair.insert(number, fair.parse().unwrap());
            }

            let price = Number::new(row["price"].parse().unwrap());
            let attributes = row
                .iter()
                .filter(|(name, _)| !Self::JUDGED.contains(*name))
                .filter(|(name, _)| !["number", "source", "price"].contains(*name))
                .map(|(name, text)| (Variable::new(name), value(text)))
                .collect();
            let offer = Offer::new(Some(Money::new(price, Currency::new("AED"))), attributes);
            let title = format!("{} {}", row["kind"], row["year"]);

            cars.listings.push(
                Listing::new(
                    task(),
                    number,
                    ItemId::found(&source, None, place),
                    source,
                    place,
                    &title,
                    None,
                )
                .with_offer(offer),
            );
        }

        cars
    }

    pub fn listings(&self) -> &[Listing] {
        &self.listings
    }

    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    pub fn benchmark_rank(&self, number: ListingNumber) -> Option<u32> {
        self.benchmark_ranks.get(&number).copied()
    }

    pub fn benchmark_fair(&self) -> &BTreeMap<ListingNumber, f64> {
        &self.benchmark_fair
    }
}

// a line for each row, no quotes, and a blank where nothing is said
fn rows(text: &'static str) -> Vec<BTreeMap<&'static str, &'static str>> {
    let mut lines = text.lines();
    let names = lines.next().unwrap().split(',').collect::<Vec<_>>();

    lines
        .map(|line| names.iter().copied().zip(line.split(',')))
        .map(|cells| cells.filter(|(_, cell)| !cell.is_empty()).collect())
        .collect()
}

fn value(text: &str) -> Value {
    match (text, text.parse()) {
        ("yes", _) => Value::Flag(true),
        ("no", _) => Value::Flag(false),
        (_, Ok(number)) => Value::number(number),
        (text, Err(_)) => Value::text(text),
    }
}

fn kind(row: &BTreeMap<&str, &str>) -> Kind {
    let is = |name: &str, text: &str| {
        Condition::new(Variable::new(name), Test::OneOf(vec![Value::text(text)]))
    };
    let year = |name: &str| row.get(name).map(|year| Number::new(year.parse().unwrap()));

    let mut covers = vec![is("kind", row["kind"])];
    covers.extend(row.get("fuel").map(|fuel| is("fuel", fuel)));
    covers.extend(row.get("trim").map(|trim| is("trim", trim)));
    let from = year("from_year").map(Test::AtLeast);
    let to = year("to_year").map(Test::AtMost);
    covers
        .extend(from.into_iter().chain(to).map(|test| Condition::new(Variable::new("year"), test)));

    let covered = ["kind", "from_year", "to_year", "fuel", "trim"];
    let facts = row
        .iter()
        .filter(|(name, _)| !covered.contains(*name))
        .map(|(name, text)| {
            let source = Source::new(text, "https://example.com");

            KindFact::new(Variable::new(name), value(text), source)
        })
        .collect();
    let name = [row.get("kind"), row.get("trim"), row.get("fuel")]
        .into_iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>()
        .join(" ");

    Kind::new(KindName::new(&name), covers, facts, Vec::new()).unwrap()
}

// a car for a family of three in Dubai, up to 80,000 AED, cheap to own as a whole and sold on in a year at little loss;
// GCC, no serious accident, and curtain airbags for the child in the back
pub fn brief() -> Criteria {
    criteria(vec![
        wish("cost_a_year", 30, even(16_000.0, 6_000.0)),
        wish("below_fair_percent", 20, even(-10.0, 15.0)),
        wish("reliability", 20, even(4.0, 9.0)),
        wish("crash_stars", 10, even(3.0, 5.0)),
        wish("km", 10, even(130_000.0, 30_000.0)),
        wish("space", 10, even(60.0, 90.0)),
    ])
}

// what they said of the shopper's picks: a dealer who lists below the market with nothing to show for it, a car driven
// 30,000 to 45,000 km a year, a tight rear seat, a weak engine on the highway
pub fn criticism() -> Criteria {
    criteria(vec![
        wish("cost_a_year", 25, even(16_000.0, 6_000.0)),
        wish("below_fair_percent", 15, even(-10.0, 15.0)),
        wish("reliability", 20, even(4.0, 9.0)),
        wish("crash_stars", 10, even(3.0, 5.0)),
        wish("km_a_year", 15, even(30_000.0, 12_000.0)),
        wish("space", 15, even(70.0, 92.0)),
        wish("highway", 10, even(60.0, 100.0)),
        wish(
            "seller_type",
            10,
            Scale::Graded(vec![
                (Value::text("owner"), Score::new(100)),
                (Value::text("dealer"), Score::new(30)),
            ]),
        ),
    ])
}

fn criteria(wishes: Vec<Wish>) -> Criteria {
    let limit = |name: &str, test: Test| Limit::new(Condition::new(Variable::new(name), test), "");
    let driver =
        |name: &str, in_a_year: f64| PriceDriver::new(Variable::new(name), Number::new(in_a_year));

    Criteria::new(
        Currency::new("AED"),
        vec![
            limit("price", Test::AtMost(Number::new(80_000.0))),
            limit("year", Test::AtLeast(Number::new(2018.0))),
            limit("km", Test::AtMost(Number::new(130_000.0))),
            limit("specs", Test::OneOf(vec![Value::text("gcc")])),
            limit("export_only", Test::NoneOf(vec![Value::Flag(true)])),
            limit("curtain_airbags", Test::OneOf(vec![Value::Flag(true)])),
            limit("accidents", Test::NoneOf(vec![Value::text("serious")])),
        ],
        wishes,
        Comparison::new(
            vec![
                Variable::new("kind"),
                Variable::new("fuel"),
                Variable::new("specs"),
            ],
            vec![
                driver("year", -1.0),
                driver("km", 15_000.0),
                driver("trim", 0.0),
            ],
        ),
        ["fuel_a_year", "upkeep_a_year"]
            .map(|cost| YearlyCost::new(Variable::new(cost), Number::default()))
            .to_vec(),
        Number::new(1.0),
        Score::new(70),
    )
    .unwrap()
}

fn wish(name: &str, weight: u32, scale: Scale) -> Wish {
    Wish::new(Concern::Fit, Variable::new(name), weight, scale, "")
}

fn even(nothing: f64, full: f64) -> Scale {
    Scale::Even {
        nothing: Number::new(nothing),
        full: Number::new(full),
    }
}
