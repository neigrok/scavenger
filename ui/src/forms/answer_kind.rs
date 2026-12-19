// what an order is answered with (docs/order-content.md), and the content a new form starts from for each. The kind is
// written in it, items too: an order that leaves it out is taken for items, whatever its want asks
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerKind {
    Items,
    Market,
    Report,
    Research,
}

impl AnswerKind {
    pub fn all() -> [AnswerKind; 4] {
        [
            AnswerKind::Items,
            AnswerKind::Market,
            AnswerKind::Report,
            AnswerKind::Research,
        ]
    }

    pub fn parsed(value: &str) -> Option<AnswerKind> {
        Self::all().into_iter().find(|kind| kind.value() == value)
    }

    pub fn value(self) -> &'static str {
        match self {
            AnswerKind::Items => "items",
            AnswerKind::Market => "market",
            AnswerKind::Report => "report",
            AnswerKind::Research => "research",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AnswerKind::Items => "things on offer",
            AnswerKind::Market => "a market",
            AnswerKind::Report => "a report",
            AnswerKind::Research => "research",
        }
    }

    // each kind's fields, empty, as docs/market-orders.md, report-orders.md and research-orders.md give them
    pub fn content(self) -> &'static str {
        match self {
            AnswerKind::Items => "{\n  \"answer\": \"items\",\n  \"want\": \"\"\n}",
            AnswerKind::Market => {
                "{\n  \"answer\": \"market\",\n  \"category\": \"\",\n  \"want\": \"\",\n  \"location\": \"\"\n}"
            }
            AnswerKind::Report => {
                "{\n  \"answer\": \"report\",\n  \"want\": \"\",\n  \"extra\": {\n    \"questions\": [\"\"]\n  }\n}"
            }
            AnswerKind::Research => {
                "{\n  \"answer\": \"research\",\n  \"want\": \"\",\n  \"extra\": {\n    \"brief\": \"\",\n    \"checks\": [],\n    \"notes\": \"\"\n  }\n}"
            }
        }
    }
}
