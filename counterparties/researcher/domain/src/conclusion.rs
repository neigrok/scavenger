use crate::brief::{Need, Weight};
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

// how well a thing meets a need, as far as anyone says
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meets {
    Yes,
    Partly,
    No,
    Unknown,
}

impl Meets {
    pub fn name(self) -> &'static str {
        match self {
            Meets::Yes => "yes",
            Meets::Partly => "partly",
            Meets::No => "no",
            Meets::Unknown => "unknown",
        }
    }
}

// how a thing stands on one need, in a few words why, and the claim that says so
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    need: Need,
    meets: Meets,
    why: String,
    source: Option<Claim>,
}

impl Judged {
    pub fn new(need: &Need, meets: Meets, why: &str, source: Option<Claim>) -> Self {
        Self {
            need: need.clone(),
            meets,
            why: why.trim().to_owned(),
            source,
        }
    }

    pub fn need(&self) -> &Need {
        &self.need
    }

    pub fn meets(&self) -> Meets {
        self.meets
    }

    pub fn why(&self) -> &str {
        &self.why
    }

    pub fn source(&self) -> Option<&Claim> {
        self.source.as_ref()
    }
}

// a thing that would do, as it is searched for: its name, an order's content for it (docs/order-content.md), the
// segment its market is read by (docs/market-orders.md §1), and how every one of it stands on each need
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    name: String,
    terms: String,
    segment: Option<String>,
    judged: Vec<Judged>,
}

impl Want {
    pub fn new(name: &str, terms: &str, segment: Option<&str>) -> Self {
        Self {
            name: name.trim().to_owned(),
            terms: terms.to_owned(),
            segment: segment.map(str::to_owned),
            judged: Vec::new(),
        }
    }

    pub fn with_judged(self, judged: Vec<Judged>) -> Self {
        Self { judged, ..self }
    }

    pub fn judged(&self) -> &[Judged] {
        &self.judged
    }

    // what could hurt someone, and doesn't hold of it: such a thing is never looked for
    pub fn fails_safety(&self) -> bool {
        let fails =
            |judged: &Judged| judged.need.weight() == Weight::Safety && judged.meets == Meets::No;

        self.judged.iter().any(fails)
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

// what research came to: why, what to look for, what the person needs of it, and what else matters to them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conclusion {
    guide: Vec<GuideLine>,
    wants: Vec<Want>,
    needs: Vec<Need>,
    notes: String,
}

impl Conclusion {
    pub fn new(guide: Vec<GuideLine>, wants: Vec<Want>, needs: Vec<Need>, notes: &str) -> Self {
        Self {
            guide,
            wants,
            needs,
            notes: notes.trim().to_owned(),
        }
    }

    pub fn guide(&self) -> &[GuideLine] {
        &self.guide
    }

    pub fn wants(&self) -> &[Want] {
        &self.wants
    }

    pub fn needs(&self) -> &[Need] {
        &self.needs
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    // a conclusion stands on the research it ends: something to look for that could hurt nobody, and a guide that cites
    // what was found, if anything was. A model short of room has answered with placeholders that were neither
    pub fn founded(self, dossier: &Dossier) -> Result<Self, UnfoundedError> {
        if self.wants.is_empty() {
            return Err(UnfoundedError::NothingToLookFor);
        }

        let concluded = self.wants.len();
        let wants = self.wants.into_iter().filter(|want| !want.fails_safety()).collect::<Vec<_>>();
        if wants.is_empty() {
            return Err(UnfoundedError::Unsafe { wants: concluded });
        }
        let founded = Self { wants, ..self };

        let claims = dossier.claims().len();
        let is_cited = founded.guide.iter().any(|line| !line.sources().is_empty());
        if claims > 0 && !is_cited {
            return Err(UnfoundedError::Uncited { claims });
        }

        Ok(founded)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnfoundedError {
    #[error("it concludes with nothing to look for")]
    NothingToLookFor,
    #[error("every one of the {wants} things it concludes with fails a need of safety")]
    Unsafe { wants: usize },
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
    use crate::brief::Brief;
    use crate::dossier::{Answered, Found, Report};
    use crate::rounds::Round;

    #[test]
    fn a_conclusion_stands_only_with_something_safe_to_look_for_and_a_guide_citing_what_was_found()
    {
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
        let sharp = Need::new("No sharp edges", Weight::Safety, "a toddler at home");
        let leather = Want::new("Leather sofa", r#"{"want":"leather sofa"}"#, None);
        let metal = Want::new("Metal sofa", r#"{"want":"metal sofa"}"#, None).with_judged(vec![
            Judged::new(&sharp, Meets::No, "steel corners", Some(claim.clone())),
        ]);
        let concluded = |guide: Vec<GuideLine>, wants: Vec<Want>| {
            Conclusion::new(guide, wants, vec![sharp.clone()], "A big dog").founded(&dossier)
        };

        let cited = concluded(
            vec![GuideLine::new("Leather lasts.", vec![claim.clone()])],
            vec![metal.clone(), leather.clone()],
        );
        let unsafe_only = concluded(
            vec![GuideLine::new("Metal lasts.", vec![claim])],
            vec![metal],
        );
        let uncited = concluded(
            vec![GuideLine::new("Leather lasts.", Vec::new())],
            vec![leather.clone()],
        );
        let placeholder = concluded(Vec::new(), vec![Want::new("x", r#"{"want":"x"}"#, None)]);
        let nothing = concluded(Vec::new(), Vec::new());

        assert_eq!(
            cited.map(|conclusion| conclusion.wants().to_vec()),
            Ok(vec![leather])
        );
        assert_eq!(unsafe_only, Err(UnfoundedError::Unsafe { wants: 1 }));
        assert_eq!(uncited, Err(UnfoundedError::Uncited { claims: 1 }));
        assert_eq!(placeholder, Err(UnfoundedError::Uncited { claims: 1 }));
        assert_eq!(nothing, Err(UnfoundedError::NothingToLookFor));
    }
}
