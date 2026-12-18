use std::fmt;

use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderId(Uuid);

impl OrderId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

// what a round asks the web: what is said of a thing, or of a kind of thing
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inquiry {
    about: String,
    questions: Vec<String>,
}

impl Inquiry {
    pub fn new(about: &str, questions: &[String]) -> Self {
        let questions = questions.iter().map(|question| question.trim().to_owned());

        Self {
            about: about.trim().to_owned(),
            questions: questions.filter(|question| !question.is_empty()).collect(),
        }
    }

    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn questions(&self) -> &[String] {
        &self.questions
    }

    // the report order that asks it for the research of `research`: asked twice, it is the same order
    pub fn order(&self, research: OrderId) -> OrderId {
        let name = format!("report/{}/{}", self.about, self.questions.join("\n"));

        OrderId::new(Uuid::new_v5(&research.uuid(), name.as_bytes()))
    }
}

// a market a round reads: what such things are offered for, by the segment its market order holds
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Market {
    name: String,
    segment: String,
}

impl Market {
    pub fn new(name: &str, segment: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
            segment: segment.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn segment(&self) -> &str {
        &self.segment
    }

    // the market order that asks for it for the research of `research`: asked twice, it is the same order
    pub fn order(&self, research: OrderId) -> OrderId {
        let name = format!("market/{}", self.segment);

        OrderId::new(Uuid::new_v5(&research.uuid(), name.as_bytes()))
    }
}

// what a round asks for, or what all rounds asked for so far
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lookups {
    inquiries: Vec<Inquiry>,
    markets: Vec<Market>,
}

impl Lookups {
    pub fn new(inquiries: Vec<Inquiry>, markets: Vec<Market>) -> Self {
        Self { inquiries, markets }
    }

    pub fn inquiries(&self) -> &[Inquiry] {
        &self.inquiries
    }

    pub fn markets(&self) -> &[Market] {
        &self.markets
    }

    pub fn is_empty(&self) -> bool {
        self.inquiries.is_empty() && self.markets.is_empty()
    }

    // what of it no order asks for yet: asked again, an order would be refused for lasting longer than the first time
    pub fn unasked(self, research: OrderId, asked: &[OrderId]) -> Self {
        let inquiries = self.inquiries.into_iter();
        let markets = self.markets.into_iter();

        Self {
            inquiries: inquiries
                .filter(|inquiry| !asked.contains(&inquiry.order(research)))
                .collect(),
            markets: markets.filter(|market| !asked.contains(&market.order(research))).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookup_is_asked_once_for_each_research_by_what_it_asks() {
        let research = OrderId::new(Uuid::from_u128(1));
        let other_research = OrderId::new(Uuid::from_u128(2));
        let recalls = Inquiry::new("Big sofa", &[" Was it recalled? ".to_owned()]);
        let complaints = Inquiry::new("Big sofa", &["What do owners complain of?".to_owned()]);
        let sofas = Market::new("Big sofas", r#"{"want":"big sofa"}"#);
        let lookups = Lookups::new(
            vec![recalls.clone(), complaints.clone()],
            vec![sofas.clone()],
        );

        let asked_again = Inquiry::new("Big sofa", &["Was it recalled?".to_owned()]);
        let unasked = lookups.unasked(research, &[asked_again.order(research)]);

        assert_eq!(unasked, Lookups::new(vec![complaints], vec![sofas.clone()]));
        assert_ne!(recalls.order(research), recalls.order(other_research));
        assert_ne!(recalls.order(research), sofas.order(research));
    }
}
