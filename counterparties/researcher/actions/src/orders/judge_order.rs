use async_trait::async_trait;
use counterparty::taking::broker::{Order, Wanted};
use counterparty::taking::judge::{Judge, JudgeError};
use counterparty_domain::answer::Answer;
use researcher_domain::brief::Brief;

use crate::wire::BriefIn;

// a research order says what someone is after and what matters to them in fields of its own (docs/research-orders.md),
// so it is read without a model
pub struct JudgeOrder;

#[async_trait]
impl Judge<Brief> for JudgeOrder {
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Research]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<Brief>, JudgeError> {
        let content = match serde_json::from_str::<BriefIn>(order.content()) {
            Ok(content) => content,
            // an order never changes: one that can't be read now never will be
            Err(error) => {
                return Ok(Answer::No {
                    reason: format!("The order doesn't read as a research order: {error}."),
                });
            }
        };

        Ok(content.brief().answer())
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::order;
    use researcher_domain::brief::{Need, Weight};

    use super::*;

    #[tokio::test]
    async fn a_research_order_is_read_by_what_its_owner_is_after_and_one_after_nothing_is_a_no() {
        let whole = order(
            1,
            r#"{"answer":"research","want":"A big sofa","extra":{"brief":"A family with a big dog",
                "needs":[{"what":"No sharp edges","weight":"safety","why":"a toddler at home"}],"notes":"They like grey"}}"#,
        );
        let blank = order(2, r#"{"answer":"research","want":" "}"#);

        let brief = JudgeOrder.judge(&whole).await.unwrap();
        let unread = JudgeOrder.judge(&blank).await.unwrap();

        let needs = vec![Need::new(
            "No sharp edges",
            Weight::Safety,
            "a toddler at home",
        )];
        let expected = Brief::new(
            "A big sofa",
            "A family with a big dog",
            needs,
            "They like grey",
        );
        assert_eq!(brief.query(), Some(&expected));
        assert_eq!(
            unread.reason(),
            "The order doesn't say what someone is after."
        );
    }
}
