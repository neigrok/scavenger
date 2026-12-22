use crate::buying::value::Variable;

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
