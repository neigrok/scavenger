#![allow(clippy::unwrap_used)]

mod cars;

use shopper_domain::buying::criteria::Criteria;
use shopper_domain::buying::dossier::Dossier;
use shopper_domain::buying::purchase::Purchase;
use shopper_domain::buying::ranking::Ranking;
use shopper_domain::buying::value::{Value, Variable};
use shopper_domain::listing::ListingNumber;

use crate::cars::{Cars, task};

#[test]
fn a_brief_alone_brings_to_the_top_what_the_benchmark_has_near_its_own() {
    let cars = Cars::frozen();

    let (_, ranking) = ranked(&cars, cars::brief());

    let leading = ranking.places().iter().take(10).map(|place| place.listing());
    let benchmark_ranks = leading.map(|number| cars.benchmark_rank(number)).collect::<Vec<_>>();
    assert_eq!(
        benchmark_ranks,
        [
            Some(51),
            Some(14),
            Some(48),
            Some(34),
            Some(16),
            Some(2),
            None,
            Some(8),
            Some(40),
            Some(160),
        ]
    );
}

#[test]
fn what_was_said_against_the_shoppers_picks_puts_each_of_them_far_down_or_out() {
    let cars = Cars::frozen();
    let mazda_3 = ListingNumber::new(105);
    let cx_30 = ListingNumber::new(770);
    let kicks = ListingNumber::new(1167);
    let yaris = ListingNumber::new(502);

    let (_, before) = ranked(&cars, cars::brief());
    let (_, after) = ranked(&cars, cars::criticism());

    let place = |ranking: &Ranking, number: ListingNumber| {
        ranking.places().iter().position(|place| place.listing() == number).map(|at| at + 1)
    };
    let moved = [mazda_3, cx_30, kicks, yaris]
        .map(|number| (place(&before, number), place(&after, number)));
    assert_eq!(
        moved,
        [
            (Some(2), Some(36)),
            (Some(5), Some(53)),
            (Some(36), Some(92)),
            (None, None),
        ]
    );
    assert_eq!(
        after.exclusion(yaris).map(|excluded| excluded.reason().words()),
        Some("curtain_airbags is yes")
    );
}

#[test]
fn a_fair_price_read_from_the_offers_alone_is_the_benchmarks_within_a_few_percent() {
    let cars = Cars::frozen();

    let (dossiers, _) = ranked(&cars, cars::brief());

    let mut gaps = dossiers
        .iter()
        .filter_map(|dossier| {
            let theirs = cars.benchmark_fair().get(&dossier.listing())?;
            let ours = dossier.value(&Variable::new(Variable::FAIR_PRICE))?;

            Some((Value::as_number(ours)?.value() / theirs - 1.0).abs())
        })
        .collect::<Vec<_>>();
    gaps.sort_by(f64::total_cmp);
    let priced = dossiers
        .iter()
        .filter(|dossier| dossier.value(&Variable::new(Variable::FAIR_PRICE)).is_some());

    let middle_gap = gaps[gaps.len() / 2];
    assert!(middle_gap < 0.04, "the middle gap is {middle_gap}");
    assert_eq!((gaps.len(), cars.benchmark_fair().len()), (291, 293));
    assert_eq!((priced.count(), cars.listings().len()), (1250, 1412));
}

fn ranked(cars: &Cars, criteria: Criteria) -> (Vec<Dossier>, Ranking) {
    let purchase = Purchase::new(task()).decided_by(criteria);
    let dossiers = purchase.dossiers(cars.listings(), cars.kinds(), &[], &[]);
    let ranking = purchase.ranking(&dossiers).unwrap();

    (dossiers, ranking)
}
