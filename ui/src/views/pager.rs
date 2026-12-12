use maud::{Markup, html};

use crate::newest_first::{NewerPage, NewestFirst};
use crate::views::links::ListLink;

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

pub fn pager(newest_first: &NewestFirst, list: &ListLink) -> Markup {
    html! {
        nav.pager {
            @match newest_first.newer() {
                Some(NewerPage::Newest) => a.newer href=(list.page(None)) { "← Newest" },
                Some(NewerPage::Upto(upto)) => a.newer href=(list.page(Some(upto))) { "← Newer" },
                None => {}
            }
            @if let Some(older) = newest_first.older() {
                a.older href=(list.page(Some(older))) { "Older →" }
            }
        }
    }
}
