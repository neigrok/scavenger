use std::collections::BTreeMap;

use crate::buying::condition::Condition;
use crate::buying::value::{Number, Value, Variable};

// what a page says of a kind, and where
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    says: String,
    url: String,
}

impl Source {
    pub fn new(says: &str, url: &str) -> Self {
        Self {
            says: says.trim().to_owned(),
            url: url.trim().to_owned(),
        }
    }

    pub fn says(&self) -> &str {
        &self.says
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindFact {
    variable: Variable,
    value: Value,
    source: Source,
    // how used a one it is told of, as an offer says it: "year 2016, km 150000". Empty when it is true of any
    told_of: BTreeMap<Variable, Number>,
}

impl KindFact {
    pub fn new(variable: Variable, value: Value, source: Source) -> Self {
        Self {
            variable,
            value,
            source,
            told_of: BTreeMap::new(),
        }
    }

    pub fn with_told_of(self, told_of: BTreeMap<Variable, Number>) -> Self {
        Self { told_of, ..self }
    }

    pub fn told_of(&self) -> &BTreeMap<Variable, Number> {
        &self.told_of
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn source(&self) -> &Source {
        &self.source
    }
}

// what a kind is called, the same however it is spelt
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KindName(String);

impl KindName {
    pub fn new(name: &str) -> Self {
        Self(name.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn key(&self) -> String {
        Variable::new(&self.0).as_str().to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KindError {
    #[error("a kind needs a name")]
    Nameless,
    #[error(
        "\"{0}\" says of no offer whether it is one: say what its offers have in common, as their kind and years"
    )]
    CoversAll(String),
    #[error("\"{0}\" is an offer's own, or worked out from it: it is no fact of its kind")]
    NoFact(Variable),
}

// a model, a trim or a generation: which offers it covers, and what is true of every one of them, each fact with who says
// so. It is looked up once and kept from one purchase to the next
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    name: KindName,
    covers: Vec<Condition>,
    facts: Vec<KindFact>,
    // what was looked for and nobody says
    unfound: Vec<Variable>,
    version: u32,
}

impl Kind {
    pub fn new(
        name: KindName,
        covers: Vec<Condition>,
        facts: Vec<KindFact>,
        unfound: Vec<Variable>,
    ) -> Result<Self, KindError> {
        if name.key().is_empty() {
            return Err(KindError::Nameless);
        }
        if covers.is_empty() {
            return Err(KindError::CoversAll(name.0));
        }
        let own = facts.iter().map(KindFact::variable).find(|variable| {
            variable.is_worked_out()
                || [Variable::PRICE, Variable::KIND].contains(&variable.as_str())
        });
        if let Some(variable) = own {
            return Err(KindError::NoFact(variable.clone()));
        }

        Ok(Self {
            name,
            covers,
            facts,
            unfound,
            version: 1,
        })
    }

    pub fn restored(
        name: KindName,
        covers: Vec<Condition>,
        facts: Vec<KindFact>,
        unfound: Vec<Variable>,
        version: u32,
    ) -> Self {
        Self {
            name,
            covers,
            facts,
            unfound,
            version,
        }
    }

    // the same kind looked up again: a variable learnt anew is told as it was learnt last
    pub fn learned(self, anew: Kind) -> Self {
        let Kind {
            covers,
            facts,
            unfound,
            ..
        } = anew;
        let kept = self
            .facts
            .into_iter()
            .filter(|kept| facts.iter().all(|fact| fact.variable() != kept.variable()));
        let facts = kept.chain(facts.iter().cloned()).collect::<Vec<_>>();

        let mut missing = Vec::new();
        for variable in self.unfound.into_iter().chain(unfound) {
            let is_told = facts.iter().any(|fact| *fact.variable() == variable);
            if !is_told && !missing.contains(&variable) {
                missing.push(variable);
            }
        }

        Self {
            covers,
            facts,
            unfound: missing,
            version: self.version + 1,
            ..self
        }
    }

    // an offer that doesn't say what a condition asks isn't covered: a trim's facts aren't told of an unnamed trim
    pub fn covers_offer(&self, attributes: &BTreeMap<Variable, Value>) -> bool {
        self.covers.iter().all(|condition| {
            attributes.get(condition.variable()).and_then(|value| condition.holds(value))
                == Some(true)
        })
    }

    pub fn name(&self) -> &KindName {
        &self.name
    }

    pub fn covers(&self) -> &[Condition] {
        &self.covers
    }

    pub fn facts(&self) -> &[KindFact] {
        &self.facts
    }

    pub fn unfound(&self) -> &[Variable] {
        &self.unfound
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}
