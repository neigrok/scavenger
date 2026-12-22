use crate::buying::value::Variable;

// when a sceptic reads what decides a purchase: as it is written, and once more beside the finalists, of which all is known
// by then
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Written,
    Finalists,
}

// at each stage, how many of the things their person told had been said when the criteria were read against them
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    written: usize,
    finalists: usize,
}

impl Heard {
    pub fn new(written: usize, finalists: usize) -> Self {
        Self { written, finalists }
    }

    pub fn at(&self, stage: Stage) -> usize {
        match stage {
            Stage::Written => self.written,
            Stage::Finalists => self.finalists,
        }
    }

    pub fn with(self, stage: Stage, told: usize) -> Self {
        match stage {
            Stage::Written => Self {
                written: told,
                ..self
            },
            Stage::Finalists => Self {
                finalists: told,
                ..self
            },
        }
    }
}

// something a person's words ask for that nothing decides their purchase by: those words, what would measure it, and what
// it could cost them
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Omission {
    words: String,
    variable: Variable,
    why: String,
}

impl Omission {
    pub fn new(words: &str, variable: Variable, why: &str) -> Self {
        Self {
            words: words.trim().to_owned(),
            variable,
            why: why.trim().to_owned(),
        }
    }

    // whether it rests on what they did say, however it is spelt
    pub fn is_quoted_from(&self, said: &str) -> bool {
        let quoted = Variable::new(&self.words);

        !quoted.as_str().is_empty() && Variable::new(said).as_str().contains(quoted.as_str())
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn variable(&self) -> &Variable {
        &self.variable
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}
