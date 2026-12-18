use crate::market::Segment;

// what counterparties look for, as an order's content in JSON: the agent writes it and counterparties read it, the shopper never
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms(String);

impl Terms {
    pub fn new(json: &str) -> Self {
        Self(json.to_owned())
    }

    pub fn json(&self) -> &str {
        &self.0
    }
}

// a want's number within its goal, as the agent names it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WantNumber(u32);

impl WantNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

// one thing to look for, how people call it, and the segment whose market its price is read against
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWant {
    name: String,
    terms: Terms,
    segment: Option<Segment>,
}

impl NewWant {
    pub fn new(name: &str, terms: Terms) -> Self {
        Self {
            name: name.to_owned(),
            terms,
            segment: None,
        }
    }

    pub fn with_segment(self, segment: Option<Segment>) -> Self {
        Self { segment, ..self }
    }
}

// one of the things any of which would do; its revision is the goal's that last changed its terms, so a want changed
// and then changed back is not the one asked for before. Its segment is asked for apart, so changing it changes no
// revision
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    number: WantNumber,
    name: String,
    terms: Terms,
    segment: Option<Segment>,
    revision: u32,
}

impl Want {
    pub fn new(number: WantNumber, want: &NewWant, revision: u32) -> Self {
        Self {
            number,
            name: want.name.clone(),
            terms: want.terms.clone(),
            segment: want.segment.clone(),
            revision,
        }
    }

    pub fn number(&self) -> WantNumber {
        self.number
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    pub fn segment(&self) -> Option<&Segment> {
        self.segment.as_ref()
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }
}

// an inquiry's number within its goal, as the agent names it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InquiryNumber(u32);

impl InquiryNumber {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

// questions about a thing or a kind of thing, for those who know it and don't sell it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewInquiry {
    about: String,
    questions: Vec<String>,
}

impl NewInquiry {
    pub fn new(about: &str, questions: &[String]) -> Self {
        Self {
            about: about.to_owned(),
            questions: questions.to_vec(),
        }
    }
}

// one of the things a goal wants to know. It never changes: other questions are another inquiry, and the revision it
// came with tells it from one that had its number before
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inquiry {
    number: InquiryNumber,
    about: String,
    questions: Vec<String>,
    revision: u32,
}

impl Inquiry {
    pub fn new(number: InquiryNumber, inquiry: &NewInquiry, revision: u32) -> Self {
        Self {
            number,
            about: inquiry.about.clone(),
            questions: inquiry.questions.clone(),
            revision,
        }
    }

    pub fn number(&self) -> InquiryNumber {
        self.number
    }

    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn questions(&self) -> &[String] {
        &self.questions
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Safety,
    Must,
    Nice,
}

impl Weight {
    pub fn name(self) -> &'static str {
        match self {
            Weight::Safety => "safety",
            Weight::Must => "must",
            Weight::Nice => "nice",
        }
    }
}

// one thing a careful buyer would verify here, and why
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    what: String,
    weight: Weight,
}

impl Check {
    pub fn new(what: &str, weight: Weight) -> Self {
        Self {
            what: what.to_owned(),
            weight,
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GoalError {
    #[error(
        "nothing is left to look for: a goal has at least one want, something to find out, or a brief to research"
    )]
    Nothing,
    #[error("it has no want {}: its wants are {}", .number.value(), .wants.join(", "))]
    UnknownWant {
        number: WantNumber,
        wants: Vec<String>,
    },
    #[error("it has nothing to find out by the number {}", .0.value())]
    UnknownInquiry(InquiryNumber),
}

// what an errand is after: one want or several, any of which would do, what to find out about such things, what to check
// of each one found, and the person's taste in plain words. A goal with neither wants nor a brief is a question: all there
// is to it is to find out
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    title: String,
    // what matters to them when they named no thing, for research to find out what would do; empty when they named it
    brief: String,
    wants: Vec<Want>,
    inquiries: Vec<Inquiry>,
    checks: Vec<Check>,
    notes: String,
    // counts its changes, a want's included
    revision: u32,
}

// a new name, new terms or a new segment for one of a goal's wants
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantChange {
    pub number: WantNumber,
    pub name: Option<String>,
    pub terms: Option<Terms>,
    pub segment: Option<Segment>,
}

// what to change in a goal: all that is left out stays as it is
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoalChange {
    pub title: Option<String>,
    pub brief: Option<String>,
    pub added: Vec<NewWant>,
    pub changed: Vec<WantChange>,
    pub dropped: Vec<WantNumber>,
    pub inquiries_added: Vec<NewInquiry>,
    pub inquiries_dropped: Vec<InquiryNumber>,
    pub checks: Option<Vec<Check>>,
    pub notes: Option<String>,
}

impl Goal {
    pub fn new(
        title: &str,
        brief: &str,
        wants: &[NewWant],
        inquiries: &[NewInquiry],
        checks: Vec<Check>,
        notes: &str,
    ) -> Result<Self, GoalError> {
        if brief.is_empty() && wants.is_empty() && inquiries.is_empty() {
            return Err(GoalError::Nothing);
        }

        let wants = (1..)
            .zip(wants)
            .map(|(number, want)| Want::new(WantNumber::new(number), want, 1))
            .collect();
        let inquiries = (1..)
            .zip(inquiries)
            .map(|(number, inquiry)| Inquiry::new(InquiryNumber::new(number), inquiry, 1))
            .collect();

        Ok(Self::restored(
            title, brief, wants, inquiries, checks, notes, 1,
        ))
    }

    // a goal as it was kept
    pub fn restored(
        title: &str,
        brief: &str,
        wants: Vec<Want>,
        inquiries: Vec<Inquiry>,
        checks: Vec<Check>,
        notes: &str,
        revision: u32,
    ) -> Self {
        Self {
            title: title.to_owned(),
            brief: brief.to_owned(),
            wants,
            inquiries,
            checks,
            notes: notes.to_owned(),
            revision,
        }
    }

    // the goal's next revision, or the goal itself when all of the change is already so
    pub fn changed(&self, change: &GoalChange) -> Result<Self, GoalError> {
        let revision = self.revision + 1;
        let mut wants = self.wants.clone();

        for dropped in &change.dropped {
            self.find_want(*dropped)?;
            wants.retain(|want| want.number != *dropped);
        }

        for changed in &change.changed {
            self.find_want(changed.number)?;

            for want in wants.iter_mut().filter(|want| want.number == changed.number) {
                if let Some(name) = &changed.name {
                    want.name = name.clone();
                }
                if let Some(segment) = &changed.segment {
                    want.segment = Some(segment.clone());
                }
                if let Some(terms) = &changed.terms
                    && terms != &want.terms
                {
                    want.terms = terms.clone();
                    want.revision = revision;
                }
            }
        }

        let last = self.wants.iter().map(|want| want.number.0).max().unwrap_or(0);
        for (number, added) in (last + 1..).zip(&change.added) {
            wants.push(Want::new(WantNumber::new(number), added, revision));
        }

        let mut inquiries = self.inquiries.clone();
        for dropped in &change.inquiries_dropped {
            self.find_inquiry(*dropped)?;
            inquiries.retain(|inquiry| inquiry.number != *dropped);
        }

        let last = self.inquiries.iter().map(|inquiry| inquiry.number.0).max().unwrap_or(0);
        for (number, added) in (last + 1..).zip(&change.inquiries_added) {
            inquiries.push(Inquiry::new(InquiryNumber::new(number), added, revision));
        }

        let brief = change.brief.clone().unwrap_or_else(|| self.brief.clone());
        if brief.is_empty() && wants.is_empty() && inquiries.is_empty() {
            return Err(GoalError::Nothing);
        }

        let changed = Self {
            title: change.title.clone().unwrap_or_else(|| self.title.clone()),
            brief,
            wants,
            inquiries,
            checks: change.checks.clone().unwrap_or_else(|| self.checks.clone()),
            notes: change.notes.clone().unwrap_or_else(|| self.notes.clone()),
            revision: self.revision,
        };
        if &changed == self {
            return Ok(changed);
        }

        Ok(Self {
            revision,
            ..changed
        })
    }

    pub fn find_want(&self, number: WantNumber) -> Result<&Want, GoalError> {
        self.wants.iter().find(|want| want.number == number).ok_or_else(|| GoalError::UnknownWant {
            number,
            wants: self
                .wants
                .iter()
                .map(|want| format!("{} ({})", want.number.value(), want.name))
                .collect(),
        })
    }

    pub fn find_inquiry(&self, number: InquiryNumber) -> Result<&Inquiry, GoalError> {
        let inquiry = self.inquiries.iter().find(|inquiry| inquiry.number == number);

        inquiry.ok_or(GoalError::UnknownInquiry(number))
    }

    // nothing is to be bought: they want to know
    pub fn is_question(&self) -> bool {
        self.wants.is_empty() && self.brief.is_empty()
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn brief(&self) -> &str {
        &self.brief
    }

    pub fn wants(&self) -> &[Want] {
        &self.wants
    }

    // the segments its wants name, each once
    pub fn segments(&self) -> Vec<&Segment> {
        let mut segments = Vec::<&Segment>::new();
        for segment in self.wants.iter().filter_map(Want::segment) {
            if !segments.contains(&segment) {
                segments.push(segment);
            }
        }

        segments
    }

    pub fn inquiries(&self) -> &[Inquiry] {
        &self.inquiries
    }

    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_moves_only_the_wants_it_names_and_one_changed_back_is_not_the_one_it_was() {
        let grey = Terms::new(r#"{"want":"grey sofa"}"#);
        let cheap = Terms::new(r#"{"want":"cheap grey sofa"}"#);
        let wants = [
            NewWant::new("grey sofa", grey.clone()),
            NewWant::new("blue sofa", Terms::new(r#"{"want":"blue sofa"}"#)),
        ];
        let red = NewWant::new("red sofa", Terms::new(r#"{"want":"red sofa"}"#));
        let sturdy = NewInquiry::new("Grey sofa", &["What breaks?".to_owned()]);
        let first = WantNumber::new(1);

        let new_terms = |terms: &Terms| GoalChange {
            changed: vec![WantChange {
                number: first,
                name: None,
                terms: Some(terms.clone()),
                segment: None,
            }],
            ..GoalChange::default()
        };
        let sofas = Segment::new(r#"{"want":"sofa","location":"Dubai"}"#);
        let changes = [
            ("cheaper", new_terms(&cheap)),
            ("cheaper again", new_terms(&cheap)),
            ("as before", new_terms(&grey)),
            (
                "red for blue",
                GoalChange {
                    added: vec![red],
                    dropped: vec![WantNumber::new(2)],
                    ..GoalChange::default()
                },
            ),
            (
                "is it sturdy",
                GoalChange {
                    inquiries_added: vec![sturdy.clone()],
                    ..GoalChange::default()
                },
            ),
            (
                "and asked anew",
                GoalChange {
                    inquiries_added: vec![sturdy],
                    inquiries_dropped: vec![InquiryNumber::new(1)],
                    ..GoalChange::default()
                },
            ),
            (
                "priced among sofas",
                GoalChange {
                    changed: vec![WantChange {
                        number: first,
                        name: None,
                        terms: None,
                        segment: Some(sofas.clone()),
                    }],
                    ..GoalChange::default()
                },
            ),
            (
                "no leather",
                GoalChange {
                    notes: Some("No leather".to_owned()),
                    ..GoalChange::default()
                },
            ),
        ];

        let mut goal = Goal::new("A sofa", "", &wants, &[], Vec::new(), "").unwrap();
        let mut lines = Vec::new();
        for (name, change) in &changes {
            goal = goal.changed(change).unwrap();
            let wants = goal
                .wants()
                .iter()
                .map(|want| {
                    format!(
                        "{} {} r{}",
                        want.number().value(),
                        want.name(),
                        want.revision()
                    )
                })
                .chain(goal.inquiries().iter().map(|inquiry| {
                    format!(
                        "inquiry {} r{}",
                        inquiry.number().value(),
                        inquiry.revision()
                    )
                }))
                .collect::<Vec<_>>();
            lines.push(format!(
                "{name}: r{}, {}",
                goal.revision(),
                wants.join(", ")
            ));
        }

        let nothing_left = GoalChange {
            dropped: vec![first, WantNumber::new(3)],
            inquiries_dropped: vec![InquiryNumber::new(2)],
            ..GoalChange::default()
        };
        let unknown = GoalChange {
            dropped: vec![WantNumber::new(2)],
            ..GoalChange::default()
        };
        assert_eq!(
            lines,
            [
                "cheaper: r2, 1 grey sofa r2, 2 blue sofa r1",
                "cheaper again: r2, 1 grey sofa r2, 2 blue sofa r1",
                "as before: r3, 1 grey sofa r3, 2 blue sofa r1",
                "red for blue: r4, 1 grey sofa r3, 3 red sofa r4",
                "is it sturdy: r5, 1 grey sofa r3, 3 red sofa r4, inquiry 1 r5",
                "and asked anew: r6, 1 grey sofa r3, 3 red sofa r4, inquiry 2 r6",
                "priced among sofas: r7, 1 grey sofa r3, 3 red sofa r4, inquiry 2 r6",
                "no leather: r8, 1 grey sofa r3, 3 red sofa r4, inquiry 2 r6",
            ]
        );
        assert_eq!(goal.segments(), [&sofas]);
        assert_eq!(goal.changed(&nothing_left), Err(GoalError::Nothing));
        assert_eq!(
            goal.changed(&unknown).map_err(|error| error.to_string()),
            Err("it has no want 2: its wants are 1 (grey sofa), 3 (red sofa)".to_owned())
        );
    }
}
