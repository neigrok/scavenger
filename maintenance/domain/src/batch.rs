use crate::question::Question;
use crate::said::Said;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    // a question asked: one asked before by the same key is left as it is
    NewQuestion(Question),
    // kept only over the version before it
    ChangedQuestion(Question),
    // said once: said again, it is left as it is
    Said(Said),
}

// what is kept together or not at all
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    writes: Vec<Write>,
}

impl Batch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(&mut self, write: Write) {
        self.writes.push(write);
    }

    pub fn writes(&self) -> &[Write] {
        &self.writes
    }
}
