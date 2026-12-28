use counterparty::placing::testing::FakeFinding;

use crate::harness::Harness;

#[tokio::test]
async fn a_broker_that_can_t_be_asked_is_told_before_what_is_remembered() {
    let scout = Harness::new();
    scout.run("search Bicycle", 1).await.unwrap();
    let bicycle =
        FakeFinding::new("big-shop", Harness::order(1), 1, "Red bicycle").with_reference("bike-1");
    scout.broker.post(&bicycle).await;
    scout.run("new", 0).await.unwrap();

    scout.broker.lose_answer_to("order").await;
    let told = scout.run("new", 0).await.unwrap();

    assert_eq!(
        told,
        "NOT CHECKED NOW: the broker at http://broker.test/ can't be reached: the answer to order was lost. \
         All below is as of the last time the broker was asked.\n\
         o1 items \"Bicycle\": open for 15 min more; asked just now\n  \
         still looking: big-shop\n  \
         not for them: car-shop\n\
         SO FAR, WHILE NOT ALL HAVE LOOKED: 1 item you haven't confirmed as seen:\n\
         i1 new \"Red bicycle\" · price unknown · big-shop\n\
         once you have read them all: scout seen 1"
    );
}

#[tokio::test]
async fn an_order_whose_answer_was_lost_is_found_again_and_never_placed_twice() {
    let scout = Harness::new();
    scout.broker.lose_answer_to("publish").await;
    scout.broker.lose_answer_to("publish").await;

    let lost = scout.run("search Bicycle", 1).await.err().unwrap();
    let found = scout.run("new o1", 0).await.unwrap();

    assert_eq!(
        [lost.to_string(), lost.next_step()],
        [
            "o1 was sent, but the broker's answer never came: the broker at http://broker.test/ can't be reached: \
             the answer to publish was lost",
            "don't place it again: `scout new o1` finds out whether the broker has it",
        ]
    );
    assert_eq!(
        found,
        "o1 items \"Bicycle\": open for 15 min more; asked just now\n  still looking: big-shop\n  \
         not for them: car-shop\nSO FAR, WHILE NOT ALL HAVE LOOKED: nothing new"
    );
}

#[tokio::test]
async fn a_cursor_scout_never_gave_confirms_nothing() {
    let scout = Harness::new();
    scout.run("search Bicycle", 1).await.unwrap();

    let ahead = scout.run("seen o1.42", 0).await.err().unwrap();
    let elsewhere = scout.run("seen o7.1", 0).await.err().unwrap();

    assert_eq!(
        [ahead.to_string(), elsewhere.to_string()],
        [
            "o1.42 is ahead of all scout has told: that ends at 0",
            "there is no order o7",
        ]
    );
}
