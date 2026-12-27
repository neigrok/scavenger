use std::fmt;

use sha2::{Digest, Sha256};

// what a thing is known by before it is had: an ad by what a list shows of it, a photo by its address. The same
// fingerprint is the same thing, which needn't be read or sent again
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fingerprint(String);

impl Fingerprint {
    // the kind names what the fingerprint stands for. It is to change with what is made of such a thing, so nothing made
    // the old way is taken for it
    pub fn new(kind: &str, shown: &[&str]) -> Self {
        let mut hash = Sha256::new();

        // each part goes with its length, so no two lists of parts run together into the same bytes
        for part in [kind].iter().chain(shown) {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }

        Self(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub fn photo(url: &str) -> Self {
        Self::new("photo", &[url])
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_is_the_same_for_the_same_parts_and_no_others() {
        let sofa = Fingerprint::new("ad", &["Big sofa", "900"]);

        assert_eq!(sofa, Fingerprint::new("ad", &["Big sofa", "900"]));
        assert_eq!(sofa.as_str().len(), 64);
        for other in [
            Fingerprint::new("ad", &["Big sofa", "800"]),
            Fingerprint::new("ad", &["Big sofa9", "00"]),
            Fingerprint::new("ad", &["Big sofa", "900", ""]),
            Fingerprint::new("ad 2", &["Big sofa", "900"]),
        ] {
            assert_ne!(sofa, other);
        }
    }
}
