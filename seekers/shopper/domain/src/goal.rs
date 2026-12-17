// what finders look for, as an order's content in JSON: the agent writes it and finders read it, the shopper never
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

// one thing to look for, and how people call it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWant {
    name: String,
    terms: Terms,
}

impl NewWant {
    pub fn new(name: &str, terms: Terms) -> Self {
        Self {
            name: name.to_owned(),
            terms,
        }
    }
}

// one of the things any of which would do; its revision is the goal's that last changed its terms, so a want changed
// and then changed back is not the one asked for before
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    number: WantNumber,
    name: String,
    terms: Terms,
    revision: u32,
}

impl Want {
    pub fn new(number: WantNumber, want: &NewWant, revision: u32) -> Self {
        Self {
            number,
            name: want.name.clone(),
            terms: want.terms.clone(),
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
    #[error("nothing is left to look for: a goal has at least one want")]
    NoWants,
    #[error("it has no want {}: its wants are {}", .number.value(), .wants.join(", "))]
    UnknownWant {
        number: WantNumber,
        wants: Vec<String>,
    },
}

// what an errand is after: one want or several, any of which would do, what to check of each thing found, and the
// person's taste in plain words
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    title: String,
    wants: Vec<Want>,
    checks: Vec<Check>,
    notes: String,
    // counts its changes, a want's included
    revision: u32,
}

// a new name or new terms for one of a goal's wants
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantChange {
    pub number: WantNumber,
    pub name: Option<String>,
    pub terms: Option<Terms>,
}

// what to change in a goal: all that is left out stays as it is
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoalChange {
    pub title: Option<String>,
    pub added: Vec<NewWant>,
    pub changed: Vec<WantChange>,
    pub dropped: Vec<WantNumber>,
    pub checks: Option<Vec<Check>>,
    pub notes: Option<String>,
}

impl Goal {
    pub fn new(
        title: &str,
        wants: &[NewWant],
        checks: Vec<Check>,
        notes: &str,
    ) -> Result<Self, GoalError> {
        if wants.is_empty() {
            return Err(GoalError::NoWants);
        }

        let wants = (1..)
            .zip(wants)
            .map(|(number, want)| Want::new(WantNumber::new(number), want, 1))
            .collect();

        Ok(Self::restored(title, wants, checks, notes, 1))
    }

    // a goal as it was kept
    pub fn restored(
        title: &str,
        wants: Vec<Want>,
        checks: Vec<Check>,
        notes: &str,
        revision: u32,
    ) -> Self {
        Self {
            title: title.to_owned(),
            wants,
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

        if wants.is_empty() {
            return Err(GoalError::NoWants);
        }

        let changed = Self {
            title: change.title.clone().unwrap_or_else(|| self.title.clone()),
            wants,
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

    pub fn title(&self) -> &str {
        &self.title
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
        let first = WantNumber::new(1);

        let new_terms = |terms: &Terms| GoalChange {
            changed: vec![WantChange {
                number: first,
                name: None,
                terms: Some(terms.clone()),
            }],
            ..GoalChange::default()
        };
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
                "no leather",
                GoalChange {
                    notes: Some("No leather".to_owned()),
                    ..GoalChange::default()
                },
            ),
        ];

        let mut goal = Goal::new("A sofa", &wants, Vec::new(), "").unwrap();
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
                .collect::<Vec<_>>();
            lines.push(format!(
                "{name}: r{}, {}",
                goal.revision(),
                wants.join(", ")
            ));
        }

        let nothing_left = GoalChange {
            dropped: vec![first, WantNumber::new(3)],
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
                "no leather: r5, 1 grey sofa r3, 3 red sofa r4",
            ]
        );
        assert_eq!(goal.changed(&nothing_left), Err(GoalError::NoWants));
        assert_eq!(
            goal.changed(&unknown).map_err(|error| error.to_string()),
            Err("it has no want 2: its wants are 1 (grey sofa), 3 (red sofa)".to_owned())
        );
    }
}
