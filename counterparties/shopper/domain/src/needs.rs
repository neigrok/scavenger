use crate::report::Claim;

// how much a need weighs: what could hurt someone, what makes a thing useless without it, and what is good to have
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

    // how many points of a score a need of this weight is worth
    fn points(self) -> u32 {
        match self {
            Weight::Safety => 3,
            Weight::Must => 2,
            Weight::Nice => 1,
        }
    }
}

// one thing a person needs of what they buy, how much it weighs, and why it matters to them: what they said, or what
// follows from who they are and how they will use it, as a baby in the back or a daily highway
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    what: String,
    weight: Weight,
    why: String,
}

impl Need {
    pub fn new(what: &str, weight: Weight, why: &str) -> Self {
        Self {
            what: what.trim().to_owned(),
            weight,
            why: why.trim().to_owned(),
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

// how well a thing meets a need, as far as anyone says
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meets {
    Yes,
    Partly,
    No,
    // nobody says, which is a doubt and not a failure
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

    // the share of a need's points a thing earns, in quarters: what nobody says is worth a little, as it may well be so
    fn quarters(self) -> u32 {
        match self {
            Meets::Yes => 4,
            Meets::Partly => 2,
            Meets::Unknown => 1,
            Meets::No => 0,
        }
    }
}

// how a thing stands on one need: how well it meets it, in a few words why, and whose word that is when it isn't its
// seller's. A source is never a model's to write: it is a claim it was given
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    need: Need,
    meets: Meets,
    why: String,
    source: Option<Claim>,
}

impl Judged {
    pub fn new(need: &Need, meets: Meets, why: &str) -> Self {
        Self {
            need: need.clone(),
            meets,
            why: why.trim().to_owned(),
            source: None,
        }
    }

    pub fn with_source(self, source: Option<Claim>) -> Self {
        Self { source, ..self }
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

    // what could hurt someone, and doesn't hold: such a thing is never advised
    pub fn fails_safety(&self) -> bool {
        self.need.weight == Weight::Safety && self.meets == Meets::No
    }
}

// how well a thing meets its person's needs, from 0 to 100: each need counts by its weight, and in full, in half, a
// quarter or not at all by how well it is met. Worked out here, never told by a model, so that every point of it has a
// line behind it
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score(u32);

impl Score {
    // none for a thing judged on nothing
    pub fn new(judged: &[Judged]) -> Option<Self> {
        let most = judged.iter().map(|judged| judged.need.weight.points() * Meets::Yes.quarters());
        let most = most.sum::<u32>();
        if most == 0 {
            return None;
        }

        let earned =
            judged.iter().map(|judged| judged.need.weight.points() * judged.meets.quarters());
        let earned = earned.sum::<u32>();

        Some(Self((earned * 100 + most / 2) / most))
    }

    pub fn value(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_score_weighs_each_need_by_its_weight_and_by_how_well_it_is_met() {
        let rear_seats = Need::new(
            "Safe for a baby in the back",
            Weight::Safety,
            "a baby rides in the back",
        );
        let crashed = Need::new("Never crashed", Weight::Safety, "");
        let highway = Need::new("Steady at 120", Weight::Must, "a daily highway");
        let cheap = Need::new("Cheap to own", Weight::Must, "you said so");
        let resale = Need::new("Sells within a year", Weight::Must, "you said so");
        let camera = Need::new("A rear camera", Weight::Nice, "");

        let small_car = [
            Judged::new(&rear_seats, Meets::No, "front airbags only"),
            Judged::new(&crashed, Meets::Unknown, ""),
            Judged::new(&highway, Meets::Partly, "strains past 120"),
            Judged::new(&cheap, Meets::Yes, "2,000 AED a year"),
            Judged::new(&resale, Meets::Yes, "sells in 18 days"),
        ];
        let family_car = [
            Judged::new(&rear_seats, Meets::Yes, "seven airbags"),
            Judged::new(&crashed, Meets::Yes, "no accidents, says the seller"),
            Judged::new(&highway, Meets::Yes, "2.0 litres"),
            Judged::new(&cheap, Meets::Yes, "2,500 AED a year"),
            Judged::new(&resale, Meets::Yes, "sells in 20 days"),
            Judged::new(&camera, Meets::No, ""),
        ];

        let scores = [
            Score::new(&small_car),
            Score::new(&family_car),
            Score::new(&[]),
        ];
        let fails_safety = small_car.iter().map(Judged::fails_safety).collect::<Vec<_>>();

        assert_eq!(
            scores.map(|score| score.map(Score::value)),
            [Some(48), Some(92), None]
        );
        assert_eq!(fails_safety, [true, false, false, false, false]);
    }
}
