use operator::Operator;
use tracing::warn;

// tells the operator of a trouble once, and again only when it comes back after it passed
pub struct Alarm<'a> {
    operator: Option<&'a dyn Operator>,
    raised: bool,
}

impl<'a> Alarm<'a> {
    pub fn new(operator: Option<&'a dyn Operator>) -> Self {
        Self {
            operator,
            raised: false,
        }
    }

    pub async fn raise(&mut self, trouble: &str) {
        if self.raised {
            return;
        }
        self.raised = true;

        let Some(operator) = self.operator else {
            return;
        };
        if let Err(error) = operator.tell(trouble).await {
            warn!(%error, "the operator can't be told of a trouble");
        }
    }

    pub fn clear(&mut self) {
        self.raised = false;
    }
}
