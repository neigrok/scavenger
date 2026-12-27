use std::collections::BTreeSet;

// all a place lists now for a search that runs again and again, by the refs its findings carry (docs/rolls.md)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roll {
    refs: BTreeSet<String>,
    is_whole: bool,
}

impl Roll {
    // whole: the place lists nothing for the search beside these, so a thing missing here isn't on offer there
    pub fn new(refs: BTreeSet<String>, is_whole: bool) -> Self {
        Self { refs, is_whole }
    }

    pub fn refs(&self) -> &BTreeSet<String> {
        &self.refs
    }

    pub fn is_whole(&self) -> bool {
        self.is_whole
    }

    // Roll: 412 listings
    pub fn title(&self) -> String {
        let listings = match self.refs.len() {
            1 => "1 listing".to_owned(),
            many => format!("{many} listings"),
        };

        match self.is_whole {
            true => format!("Roll: {listings}"),
            false => format!("Roll: {listings}, and there are more"),
        }
    }
}
