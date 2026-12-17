use dubizzle_domain::finds::Finds;
use dubizzle_domain::listing::Listing;
use dubizzle_domain::search::Search;

use crate::site::{Site, SiteError};

// a search is read at most this deep: the first read of a search brings what Dubizzle already lists for it,
// within reason
const PAGES: u32 = 3;

// reads a search newest first, until a page brings nothing the order hasn't found, or its last page
pub struct ReadSearch<'a> {
    site: &'a dyn Site,
}

impl<'a> ReadSearch<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(&self, search: &Search, finds: &Finds) -> Result<Vec<Listing>, SiteError> {
        let mut read = Vec::new();

        for page in 1..=PAGES {
            let found = self.site.search(search, page).await?;
            let known = finds.knows_all(search, found.listings());

            read.extend_from_slice(found.listings());

            if known || found.is_last() {
                break;
            }
        }

        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use dubizzle_domain::search::Section;

    use super::*;
    use crate::site::Found;
    use crate::testing::{FakeSite, listing};

    #[tokio::test]
    async fn a_new_search_is_read_three_pages_deep_and_a_known_one_until_a_page_brings_nothing_new()
    {
        let sofas = Search::new(Section::Classifieds, "corner sofa", None, None);
        let site = FakeSite::new();
        let mut finds = Finds::new();

        site.pages.lock().await.extend([
            Found::new(vec![listing("104", 900), listing("103", 800)], false),
            Found::new(vec![listing("102", 700)], false),
            Found::new(vec![listing("101", 600)], false),
            Found::new(vec![listing("100", 500)], true),
        ]);

        let first = ReadSearch::new(&site).run(&sofas, &finds).await.unwrap();
        finds.add(&sofas, &first);

        let second = ReadSearch::new(&site).run(&sofas, &finds).await.unwrap();

        let ids = |read: &[Listing]| {
            read.iter().map(|listing| listing.id().as_str().to_owned()).collect::<Vec<_>>()
        };

        assert_eq!(ids(&first), ["104", "103", "102", "101"]);
        assert_eq!(ids(&second), ["104", "103"]);
        assert_eq!(*site.searched.lock().await, [1, 2, 3, 1]);
    }
}
