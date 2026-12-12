use maud::{Markup, html};

use crate::newest_first::{NewerPage, NewestFirst};

pub trait Paged {
    fn page_link(&self, upto: Option<u64>) -> String;
}

pub fn count_line(newest_first: &NewestFirst, empty: &str) -> Markup {
    html! {
        p.count {
            @match newest_first.shown() {
                Some(shown) if shown.start() == shown.end() => {
                    (shown.start()) " of " (newest_first.total())
                }
                Some(shown) => {
                    (shown.start()) "–" (shown.end()) " of " (newest_first.total()) ", newest first"
                }
                None => (empty),
            }
        }
    }
}

pub fn pager(newest_first: &NewestFirst, list: &dyn Paged) -> Markup {
    html! {
        nav.pager {
            @match newest_first.newer() {
                Some(NewerPage::Newest) => a.newer href=(list.page_link(None)) { "← Newest" },
                Some(NewerPage::Upto(upto)) => a.newer href=(list.page_link(Some(upto))) { "← Newer" },
                None => {}
            }
            @if let Some(older) = newest_first.older() {
                a.older href=(list.page_link(Some(older))) { "Older →" }
            }
        }
    }
}
