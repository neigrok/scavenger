use async_trait::async_trait;
use counterparty::taking::broker::{Order, Wanted};
use counterparty::taking::judge::{Judge, JudgeError};
use counterparty_domain::answer::Answer;
use counterparty_domain::report::Inquiry;
use serde::Deserialize;

// a report order says what to look up and what to ask in fields of their own (docs/report-orders.md), so it is read
// without a model
#[derive(Deserialize)]
struct ContentIn {
    want: String,
    extra: ExtraIn,
}

#[derive(Deserialize)]
struct ExtraIn {
    questions: Vec<String>,
}

pub struct JudgeOrder;

#[async_trait]
impl Judge<Inquiry> for JudgeOrder {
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

        Ok(inquiry.answer("reviewers and owners on YouTube"))
    }
}

#[cfg(test)]
mod tests {
    use counterparty::taking::testing::order;

    use super::*;

    #[tokio::test]
    async fn a_report_order_is_read_by_its_want_and_questions_and_one_without_them_is_a_no() {
        let whole = order(
            1,
            r#"{"answer":"report","want":"Big stroller","extra":{"questions":["Is it safe?"]}}"#,
        );
        let without_questions = order(2, r#"{"answer":"report","want":"Big stroller"}"#);

        let inquiry = JudgeOrder.judge(&whole).await.unwrap();
        let unread = JudgeOrder.judge(&without_questions).await.unwrap();

        assert_eq!(
            inquiry.reason(),
            "Looking up what reviewers and owners on YouTube say about Big stroller."
        );
        assert_eq!(
            unread.reason(),
            "The order doesn't read as a report order: missing field `extra` at line 1 column 41."
        );
    }
}
