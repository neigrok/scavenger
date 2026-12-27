use dubizzle_domain::finds::Finds;
use dubizzle_domain::query::MOST_READ;
use dubizzle_domain::search::Search;

use crate::site::{Site, SiteError};

// reads a search newest first into what the order found, until a page brings nothing new to it, its last page, or as deep
// as a search is read
pub struct ReadSearch<'a> {
    site: &'a dyn Site,
}

impl<'a> ReadSearch<'a> {
    pub fn new(site: &'a dyn Site) -> Self {
        Self { site }
    }

    pub async fn run(&self, search: &Search, finds: &mut Finds) -> Result<(), SiteError> {
        let mut read = Vec::new();
        let mut page = 0;
        let mut is_last = false;

        while read.len() < MOST_READ {
            page += 1;
            let found = self.site.search(search, page).await?;
            let is_known = finds.knows_all(search, found.listings());

            read.extend_from_slice(found.listings());
            is_last = found.is_last();

            if is_known || is_last {
                break;
            }
        }

        finds.add(search, &read);

        // Dubizzle pages no deeper than a search is read, so the last page of one that deep isn't the end of what it lists
        if is_last && read.len() < MOST_READ {
            finds.add_whole(search);
        }

        Ok(())
    }
}
