use crate::brief::Check;
use crate::dossier::{Claim, Dossier};
use crate::lookups::Lookups;

// one thing research found that bears on the choice, with the claims it rests on: a source is never a model's to write
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLine {
    says: String,
    sources: Vec<Claim>,
}

impl GuideLine {
    pub fn new(says: &str, sources: Vec<Claim>) -> Self {
        Self {
            says: says.trim().to_owned(),
            sources,
        }
    }

    pub fn says(&self) -> &str {
        &self.says
    }

    pub fn sources(&self) -> &[Claim] {
        &self.sources
    }
}

// a thing that would do, as it is searched for: its name, an order's content for it (docs/order-content.md), and the
// segment its market is read by (docs/market-orders.md §1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    name: String,
    terms: String,
    segment: Option<String>,
}

impl Want {
    pub fn new(name: &str, terms: &str, segment: Option<&str>) -> Self {
        Self {
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
            segment: segment.map(str::to_owned),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn terms(&self) -> &str {
        &self.terms
    }

    pub fn segment(&self) -> Option<&str> {
        self.segment.as_deref()
    }
}

// what research came to: why, what to look for, what to check of each thing found, and what else matters to them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conclusion {
    guide: Vec<GuideLine>,
    wants: Vec<Want>,
    checks: Vec<Check>,
    notes: String,
}

impl Conclusion {
    pub fn new(guide: Vec<GuideLine>, wants: Vec<Want>, checks: Vec<Check>, notes: &str) -> Self {
        Self {
            guide,
            wants,
            checks,
            notes: notes.trim().to_owned(),
        }
    }

    pub fn guide(&self) -> &[GuideLine] {
        &self.guide
    }

    pub fn wants(&self) -> &[Want] {
        &self.wants
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    // a conclusion stands on the research it ends: something to look for, and a guide that cites what was found, if
    // anything was. A model short of room has answered with placeholders that were neither
    pub fn founded(self, dossier: &Dossier) -> Result<Self, UnfoundedError> {
        if self.wants.is_empty() {
            return Err(UnfoundedError::NothingToLookFor);
        }

        let claims = dossier.claims().len();
        let is_cited = self.guide.iter().any(|line| !line.sources().is_empty());
        if claims > 0 && !is_cited {
            return Err(UnfoundedError::Uncited { claims });
        }

        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnfoundedError {
    #[error("it concludes with nothing to look for")]
    NothingToLookFor,
    #[error("its guide cites none of the {claims} claims it was given")]
    Uncited { claims: usize },
}

// what a round came to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Researched {
    // more to look up before it can say
    More(Lookups),
    Concluded(Conclusion),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brief::{Brief, Weight};
    use crate::dossier::{Answered, Found, Report};
    use crate::rounds::Round;

    #[test]
    fn a_conclusion_stands_only_with_something_to_look_for_and_a_guide_citing_what_was_found() {
        let brief = Brief::new(
            "A sofa that lasts",
            "A family with a big dog",
            Vec::new(),
            "",
        );
        let claim = Claim::new(
            "Leather takes claws best.",
            "Owners",
            None,
            "https://example.com/sofas/1",
        );
        let answered = Answered::new("Which last?", None, vec![claim.clone()]);
        let found = vec![Found::Report(Report::new("Sofas", vec![answered]))];
        let dossier = Dossier::new(&brief, Round::new(4, true), Lookups::default(), found);
        let leather = Want::new("Leather sofa", r#"{"want":"leather sofa"}"#, None);
        let checks = vec![Check::new("Scratch-proof", Weight::Must)];
        let concluded = |guide: Vec<GuideLine>, wants: Vec<Want>| {
            Conclusion::new(guide, wants, checks.clone(), "A big dog").founded(&dossier)
        };

        let cited = concluded(
            vec![GuideLine::new("Leather lasts.", vec![claim])],
            vec![leather.clone()],
        );
        let uncited = concluded(
            vec![GuideLine::new("Leather lasts.", Vec::new())],
            vec![leather.clone()],
        );
        let placeholder = concluded(Vec::new(), vec![Want::new("x", r#"{"want":"x"}"#, None)]);
        let nothing = concluded(Vec::new(), Vec::new());

        assert_eq!(cited.map(|conclusion| conclusion.wants().len()), Ok(1));
        assert_eq!(uncited, Err(UnfoundedError::Uncited { claims: 1 }));
        assert_eq!(placeholder, Err(UnfoundedError::Uncited { claims: 1 }));
        assert_eq!(nothing, Err(UnfoundedError::NothingToLookFor));
    }
}
