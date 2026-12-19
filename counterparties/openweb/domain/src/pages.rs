use std::collections::{BTreeMap, BTreeSet};

use counterparty_domain::report::{Claim, Grounds};

// the pages the searches brought, which a claim has to stand on: one that cites any other was remembered or made up
pub struct Pages {
    // each page by its bare address, as the search gave it
    by_bare: BTreeMap<String, String>,
}

impl Pages {
    pub fn new(pages: &BTreeSet<String>) -> Self {
        let by_bare = pages.iter().map(|page| (Self::bare(page), page.clone()));

        Self {
            by_bare: by_bare.collect(),
        }
    }

    // a page is the same one however much of its address's start and end was left out
    fn bare(url: &str) -> String {
        let url = url.trim_start_matches("https://").trim_start_matches("http://");

        url.trim_start_matches("www.").trim_end_matches('/').to_owned()
    }
}

impl Grounds for Pages {
    // a claim with the address the model cites
    type Proposed = Claim;

    fn claim(&self, proposed: &Claim) -> Option<Claim> {
        let page = self.by_bare.get(&Self::bare(proposed.url()))?;

        Some(Claim::new(
            proposed.says(),
            proposed.who(),
            proposed.when(),
            page,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_stands_on_a_page_brought_whatever_of_its_address_was_left_out_and_takes_the_address_as_brought()
     {
        let pages = Pages::new(&BTreeSet::from(["https://www.a.test/1".to_owned()]));
        let cited = |url: &str| {
            let claim = pages.claim(&Claim::new("The wheel squeaks.", "owners", None, url));
            claim.map(|claim| claim.url().to_owned())
        };

        let claims = [
            cited("https://a.test/1"),
            cited("http://www.a.test/1/"),
            cited("a.test/1"),
            cited("https://a.test/2"),
            cited("https://made-up.test/1"),
        ];

        assert_eq!(
            claims,
            [
                Some("https://www.a.test/1".to_owned()),
                Some("https://www.a.test/1".to_owned()),
                Some("https://www.a.test/1".to_owned()),
                None,
                None,
            ]
        );
    }
}
