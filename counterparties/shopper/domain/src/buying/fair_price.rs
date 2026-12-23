use std::collections::BTreeMap;

use crate::buying::criteria::Criteria;
use crate::buying::dossier::Dossier;
use crate::buying::ridge::Ridge;
use crate::buying::value::{Number, Value, Variable};
use crate::listing::ListingNumber;

// what offers like one ask for, taking what moves the price among them at its values
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FairPrice {
    amount: Number,
    // how many offers it is read from, and how far off it is of the middle one of them, in percent
    alike: usize,
    give_or_take: Number,
    // how much of its price it loses while it is held; none when a year moves nothing in its price that can be told
    loses_percent: Option<Number>,
}

impl FairPrice {
    // an offer asks more or less than such offers do for two reasons that can't be told apart: something about it that its
    // ad leaves out, and its seller's mistake. Only the second is made or lost when it is sold on
    const MISTAKEN: f64 = 0.5;

    // what is paid for it less what it sells for after the years it is held, by the year. Nobody counts on a gain
    pub fn loss_a_year(&self, price: Number, years: Number) -> Option<Number> {
        let keeps = 1.0 - self.loses_percent?.value() / 100.0;
        let mistaken = (price.value() - self.amount.value()) * Self::MISTAKEN;
        let sells_for = (price.value() - mistaken) * keeps;

        Some(Number::new(
            (price.value() - sells_for).max(0.0) / years.value(),
        ))
    }

    pub fn amount(&self) -> Number {
        self.amount
    }

    pub fn alike(&self) -> usize {
        self.alike
    }

    pub fn give_or_take(&self) -> Number {
        self.give_or_take
    }

    pub fn loses_percent(&self) -> Option<Number> {
        self.loses_percent
    }
}

// one priced offer, as a fit reads it: figures by how much of each, classes by which of each
struct Asked {
    listing: ListingNumber,
    price: f64,
    figures: Vec<f64>,
    classes: Vec<Option<String>>,
}

impl Asked {
    fn new(dossier: &Dossier, figures: &[Variable], classes: &[Variable]) -> Option<Self> {
        let price = dossier.value(&Variable::new(Variable::PRICE))?.as_number()?.value();
        if price <= 0.0 {
            return None;
        }

        let figures = figures
            .iter()
            .map(|figure| Some(dossier.value(figure)?.as_number()?.value()))
            .collect::<Option<Vec<_>>>()?;
        let classes = classes
            .iter()
            .map(|class| dossier.value(class).map(|value| value.to_string().to_lowercase()))
            .collect();

        Some(Self {
            listing: dossier.listing(),
            price: price.ln(),
            figures,
            classes,
        })
    }
}

// reads each offer's price against those alike. What moves the price is learnt from all of them together, each kind then
// departing from that as far as its own offers bear it out: a kind with few of them is read by what is true of all.
// Prices are read as ratios, so that a year takes a share of a price and not a sum
pub struct FairPrices {
    by_listing: BTreeMap<ListingNumber, FairPrice>,
}

impl FairPrices {
    // fewer offers alike than this are too few to tell a price from
    pub const FEWEST: usize = 5;
    // an offer this many times further off than the middle one is no price such offers are asked for
    const STRAY: f64 = 5.0;
    // how strongly a kind's own figures and classes are drawn to those of all
    const FIGURE_PENALTY: f64 = 3.0;
    const CLASS_PENALTY: f64 = 2.0;

    pub fn new(dossiers: &[Dossier], criteria: &Criteria) -> Self {
        let comparison = criteria.comparison();
        let is_figure = |variable: &Variable| {
            dossiers
                .iter()
                .any(|dossier| dossier.value(variable).and_then(Value::as_number).is_some())
        };
        let (figures, classes): (Vec<_>, Vec<_>) =
            comparison.drivers().iter().partition(|driver| is_figure(driver.variable()));
        let in_years = figures
            .iter()
            .map(|driver| driver.in_a_year().value() * criteria.held_years().value())
            .collect::<Vec<_>>();
        let figures = figures.iter().map(|driver| driver.variable().clone()).collect::<Vec<_>>();
        let classes = classes.iter().map(|driver| driver.variable().clone()).collect::<Vec<_>>();

        let mut groups = BTreeMap::<Vec<String>, Vec<Asked>>::new();
        for dossier in dossiers {
            let alike = comparison.alike().iter().map(|variable| {
                let value = dossier.value(variable).map(Value::to_string).unwrap_or_default();
                Variable::new(&value).as_str().to_owned()
            });

            if let Some(asked) = Asked::new(dossier, &figures, &classes) {
                groups.entry(alike.collect()).or_default().push(asked);
            }
        }
        groups.retain(|_, asked| asked.len() >= Self::FEWEST);

        let spreads = Self::spreads(&groups, figures.len());
        for asked in groups.values_mut().flatten() {
            for (figure, spread) in asked.figures.iter_mut().zip(&spreads) {
                *figure /= spread;
            }
        }
        let in_years = in_years.iter().zip(&spreads).map(|(years, spread)| years / spread);
        let in_years = in_years.collect::<Vec<_>>();

        let slopes = Self::slopes_of_all(&groups, figures.len());
        let mut by_listing = BTreeMap::new();
        for asked in groups.values() {
            by_listing.extend(Self::read(asked, &slopes, &in_years));
        }

        Self { by_listing }
    }

    pub fn of_listing(&self, listing: ListingNumber) -> Option<&FairPrice> {
        self.by_listing.get(&listing)
    }

    // how far each figure ranges within a group, so that one penalty means the same to years and to kilometres
    fn spreads(groups: &BTreeMap<Vec<String>, Vec<Asked>>, figures: usize) -> Vec<f64> {
        (0..figures)
            .map(|figure| {
                let apart = groups.values().flat_map(|asked| {
                    let middle = middle(asked.iter().map(|asked| asked.figures[figure]).collect());

                    asked.iter().map(move |asked| (asked.figures[figure] - middle).powi(2))
                });
                let apart = apart.collect::<Vec<_>>();
                let spread = (apart.iter().sum::<f64>() / apart.len().max(1) as f64).sqrt();

                if spread > 0.0 { spread } else { 1.0 }
            })
            .collect()
    }

    // how much each figure moves a price, whatever the kind
    fn slopes_of_all(groups: &BTreeMap<Vec<String>, Vec<Asked>>, figures: usize) -> Vec<f64> {
        let mut rows = Vec::new();
        let mut targets = Vec::new();

        for asked in groups.values() {
            let price = middle(asked.iter().map(|asked| asked.price).collect());
            let level = (0..figures)
                .map(|figure| middle(asked.iter().map(|asked| asked.figures[figure]).collect()))
                .collect::<Vec<_>>();

            for asked in asked {
                let apart = asked.figures.iter().zip(&level).map(|(figure, level)| figure - level);
                rows.push(apart.collect::<Vec<_>>());
                targets.push(asked.price - price);
            }
        }

        let kept = Self::without_strays(rows, targets);
        let (rows, targets) = kept.into_iter().unzip();

        match Ridge::new(rows, targets, &vec![1.0; figures]) {
            Some(fit) => fit.coefficients().to_vec(),
            None => vec![0.0; figures],
        }
    }

    // the rows whose targets a first fit isn't far off
    fn without_strays(rows: Vec<Vec<f64>>, targets: Vec<f64>) -> Vec<(Vec<f64>, f64)> {
        let width = rows.first().map_or(0, Vec::len);
        let fit = Ridge::new(rows.clone(), targets.clone(), &vec![1.0; width]);
        let off = rows
            .iter()
            .zip(&targets)
            .map(|(row, target)| (target - fit.as_ref().map_or(0.0, |fit| fit.predict(row))).abs())
            .collect::<Vec<_>>();
        let most = middle(off.clone()) * Self::STRAY;

        rows.into_iter()
            .zip(targets)
            .zip(off)
            .filter(|(_, off)| *off <= most)
            .map(|(kept, _)| kept)
            .collect()
    }

    fn read(asked: &[Asked], slopes: &[f64], in_years: &[f64]) -> Vec<(ListingNumber, FairPrice)> {
        let mut named = asked
            .iter()
            .flat_map(|asked| asked.classes.iter().enumerate())
            .filter_map(|(number, class)| Some((number, class.clone()?)))
            .collect::<Vec<_>>();
        named.sort();
        named.dedup();

        let by_all = |asked: &Asked| {
            asked.figures.iter().zip(slopes).map(|(figure, slope)| figure * slope).sum::<f64>()
        };
        let level = slopes
            .iter()
            .enumerate()
            .map(|(figure, _)| middle(asked.iter().map(|asked| asked.figures[figure]).collect()))
            .collect::<Vec<_>>();
        let row = |asked: &Asked| {
            let figures = asked.figures.iter().zip(&level).map(|(figure, level)| figure - level);
            let classes = named.iter().map(|(number, class)| {
                f64::from(u8::from(asked.classes[*number].as_ref() == Some(class)))
            });

            std::iter::once(1.0).chain(figures).chain(classes).collect::<Vec<_>>()
        };
        let penalties = std::iter::once(0.0)
            .chain(slopes.iter().map(|_| Self::FIGURE_PENALTY))
            .chain(named.iter().map(|_| Self::CLASS_PENALTY))
            .collect::<Vec<_>>();

        let left = asked.iter().map(|asked| asked.price - by_all(asked)).collect::<Vec<_>>();
        let typical = middle(left.clone());
        let off = left.iter().map(|left| (left - typical).abs()).collect::<Vec<_>>();
        let most = middle(off.clone()) * Self::STRAY;
        let fitted = (0..asked.len()).filter(|index| off[*index] <= most).collect::<Vec<_>>();
        if fitted.len() < Self::FEWEST {
            return Vec::new();
        }

        let rows = fitted.iter().map(|index| row(&asked[*index])).collect();
        let targets = fitted.iter().map(|index| left[*index]).collect();
        let Some(fit) = Ridge::new(rows, targets, &penalties) else {
            return Vec::new();
        };

        let ratios = (0..asked.len())
            .map(|index| {
                let own = match fitted.iter().position(|fitted| *fitted == index) {
                    Some(position) => fit.left_out(position),
                    None => fit.predict(&row(&asked[index])),
                };

                own + by_all(&asked[index])
            })
            .collect::<Vec<_>>();
        let misses = fitted
            .iter()
            .map(|index| (asked[*index].price - ratios[*index]).abs())
            .collect::<Vec<_>>();
        let give_or_take = Number::new((middle(misses).exp_m1() * 100.0).round());

        let own_slopes = &fit.coefficients()[1..=slopes.len()];
        let moved = in_years
            .iter()
            .zip(slopes.iter().zip(own_slopes))
            .map(|(years, (slope, own))| years * (slope + own))
            .sum::<f64>();
        let loses_percent = (moved < 0.0).then(|| Number::new(-moved.exp_m1() * 100.0));

        asked
            .iter()
            .zip(ratios)
            .map(|(asked, ratio)| {
                let fair = FairPrice {
                    amount: Number::new(ratio.exp().round()),
                    alike: fitted.len(),
                    give_or_take,
                    loses_percent,
                };

                (asked.listing, fair)
            })
            .collect()
    }
}

fn middle(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);

    match values.len() {
        0 => 0.0,
        odd if odd % 2 == 1 => values[odd / 2],
        even => (values[even / 2 - 1] + values[even / 2]) / 2.0,
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::buying::criteria::{Comparison, Concern, PriceDriver, Scale, Score, Wish};
    use crate::buying::offer::{Currency, Money, Offer};
    use crate::listing::{FindingPlace, ItemId, Listing};
    use crate::search::{CounterpartyId, OrderId};
    use crate::task::TaskId;

    #[test]
    fn a_kind_with_enough_offers_has_a_fair_price_and_what_a_year_takes_off_it_and_another_has_none()
     {
        let km = Variable::new("km");
        let criteria = Criteria::new(
            Currency::new("AED"),
            Vec::new(),
            vec![Wish::new(
                Concern::Fit,
                km.clone(),
                1,
                Scale::Even {
                    nothing: Number::new(100_000.0),
                    full: Number::new(0.0),
                },
                "",
            )],
            Comparison::new(
                vec![Variable::new("kind")],
                vec![PriceDriver::new(km.clone(), Number::new(10_000.0))],
            ),
            Vec::new(),
            Number::new(1.0),
            Score::new(70),
        )
        .unwrap();
        let car = |number: u32, kind: &str, driven: f64, price: f64| {
            let place = FindingPlace::new(OrderId::new(Uuid::from_u128(1)), u64::from(number));
            let shop = CounterpartyId::new("shop");
            let attributes = BTreeMap::from([
                (Variable::new("kind"), Value::text(kind)),
                (km.clone(), Value::number(driven)),
            ]);
            let price = Money::new(Number::new(price), Currency::new("AED"));
            let listing = Listing::new(
                TaskId::new(Uuid::from_u128(1)),
                ListingNumber::new(number),
                ItemId::found(&shop, None, place),
                shop,
                place,
                kind,
                None,
            )
            .with_offer(Offer::new(Some(price), attributes));

            Dossier::new(&listing, &[], None, criteria.currency())
        };

        // each 10,000 km takes a tenth off
        let mut cars = (0..40)
            .map(|number| {
                let driven = f64::from(number % 10);

                car(
                    number,
                    "Big car",
                    driven * 10_000.0,
                    50_000.0 * 0.9_f64.powf(driven),
                )
            })
            .collect::<Vec<_>>();
        cars.push(car(40, "Big car", 0.0, 25_000.0));
        cars.push(car(41, "Rare car", 0.0, 90_000.0));

        let fair_prices = FairPrices::new(&cars, &criteria);

        let fair = |number: u32| fair_prices.of_listing(ListingNumber::new(number));
        let new_car = fair(0).unwrap();
        let halved = fair(40).unwrap();
        assert!((new_car.amount().value() - 50_000.0).abs() < 1_000.0);
        assert!((halved.amount().value() - 50_000.0).abs() < 1_000.0);
        assert!((new_car.loses_percent().unwrap().value() - 10.0).abs() < 0.5);
        assert_eq!((new_car.alike(), fair(41)), (40, None));

        // held for two years, one asked for as such cars are, one for 10,000 more and one for 20,000 less
        let as_read = |price: f64| {
            let fair = FairPrice {
                amount: Number::new(50_000.0),
                loses_percent: Some(Number::new(10.0)),
                ..new_car.clone()
            };

            fair.loss_a_year(Number::new(price), Number::new(2.0)).map(Number::value)
        };
        assert_eq!(
            [50_000.0, 60_000.0, 30_000.0].map(as_read),
            [Some(2_500.0), Some(5_250.0), Some(0.0)]
        );
    }
}
