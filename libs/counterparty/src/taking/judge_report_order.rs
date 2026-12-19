use async_trait::async_trait;
use counterparty_domain::answer::Answer;
use counterparty_domain::report::Inquiry;
use serde::Deserialize;

use crate::taking::broker::{Order, Wanted};
use crate::taking::judge::{Judge, JudgeError};

// a report order says what to look up and what to ask in fields of their own (docs/report-orders.md §1), so it is read
// without a model, the same by every counterparty that writes reports
#[derive(Deserialize)]
struct ContentIn {
    want: String,
    extra: ExtraIn,
}

#[derive(Deserialize)]
struct ExtraIn {
    questions: Vec<String>,
}

// answers yes to a report order with those the counterparty listens to: "owners and others on Reddit"
pub struct JudgeReportOrder {
    heard: &'static str,
}

impl JudgeReportOrder {
    pub fn new(heard: &'static str) -> Self {
        Self { heard }
    }
}

#[async_trait]
impl Judge<Inquiry> for JudgeReportOrder {
    fn brings(&self) -> &'static [Wanted] {
        &[Wanted::Report]
    }

    async fn judge(&self, order: &Order) -> Result<Answer<Inquiry>, JudgeError> {
        let content = match serde_json::from_str::<ContentIn>(order.content()) {
            Ok(content) => content,
            // an order never changes: one that can't be read now never will be
            Err(error) => {
                return Ok(Answer::No {
                    reason: format!("The order doesn't read as a report order: {error}."),
                });
            }
        };

        let inquiry = Inquiry::new(&content.want, &content.extra.questions);

        Ok(inquiry.answer(self.heard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taking::testing::order;

    #[tokio::test]
    async fn a_report_order_is_read_by_its_want_and_questions_and_one_without_them_is_a_no() {
        let judge = JudgeReportOrder::new("owners and testers");
        let whole = order(
            1,
            r#"{"answer":"report","want":"Big stroller","extra":{"questions":["Is it safe?"]}}"#,
        );
        let without_questions = order(2, r#"{"answer":"report","want":"Big stroller"}"#);

        let inquiry = judge.judge(&whole).await.unwrap();
        let unread = judge.judge(&without_questions).await.unwrap();

        assert_eq!(
            (inquiry.query(), inquiry.reason()),
            (
                Some(&Inquiry::new("Big stroller", &["Is it safe?".to_owned()])),
                "Looking up what owners and testers say about Big stroller."
            )
        );
        assert_eq!(
            unread.reason(),
            "The order doesn't read as a report order: missing field `extra` at line 1 column 41."
        );
    }
}
