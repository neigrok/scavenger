use maud::{Markup, html};

use crate::broker::findings::{Finding, FindingFilter};
use crate::broker::log::{EventKind, LoggedEvent};
use crate::live::live_stream::LiveView;
use crate::views::formats::{readable_size, readable_time, short_id};
use crate::views::links::{file_link, finder_link, order_link, reference_link};

pub fn finding_card(finding: &Finding) -> Markup {
    let envelope = finding.envelope();
    let order = finding.order_id();
    let photos: Vec<_> = finding.files().iter().filter(|file| file.is_image()).collect();
    let others: Vec<_> = finding.files().iter().filter(|file| !file.is_image()).collect();

    html! {
        article.finding id=(format!("finding-{}", finding.posted_seq().value())) {
            @if !photos.is_empty() {
                div.gallery {
                    div.photos {
                        @for photo in &photos {
                            img src=(file_link(order, finding.n(), photo.name())) alt=(photo.name().as_str()) loading="lazy";
                        }
                    }
                    @if photos.len() > 1 {
                        span.photo-count { (photos.len()) " photos" }
                    }
                }
            }
            div.about {
                h2 { (envelope.title()) }
                p.observed { (readable_time(envelope.observed_at())) }
                dl.facts {
                    dt { "Finder" }
                    dd {
                        a href=(finder_link(finding.holder())) {
                            (finding.holder().as_str())
                        }
                    }
                    dt { "Order" }
                    dd {
                        a href=(order_link(order)) { (short_id(order.uuid())) }
                        " · slot " (finding.n())
                    }
                    @if let Some(reference) = envelope.reference() {
                        dt { "Ref" }
                        dd {
                            a href=(reference_link(reference)) {
                                (reference)
                            }
                        }
                    }
                    @match (envelope.web_url(), envelope.url()) {
                        (Some(url), _) => {
                            dt { "Found at" }
                            dd.url { a href=(url) rel="noreferrer noopener nofollow" target="_blank" { (url) } }
                        }
                        (None, Some(url)) => {
                            dt { "Found at" }
                            dd.url { (url) }
                        }
                        (None, None) => {}
                    }
                }
                @if !others.is_empty() {
                    ul.files {
                        @for file in &others {
                            li {
                                a href=(file_link(order, finding.n(), file.name())) { (file.name().as_str()) }
                                " "
                                span.file-meta { (file.media_type()) " · " (readable_size(file.size())) }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub struct FindingCards {
    filter: FindingFilter,
}

impl FindingCards {
    pub fn new(filter: FindingFilter) -> Self {
        Self { filter }
    }
}

impl LiveView for FindingCards {
    fn item(&self, event: &LoggedEvent) -> Option<Markup> {
        match event.kind() {
            EventKind::FindingPosted(posted) if self.filter.admits(posted) => {
                Some(finding_card(&posted.finding(event.seq())))
            }
            EventKind::FinderRegistered { .. }
            | EventKind::FinderUnregistered { .. }
            | EventKind::OrderPublished { .. }
            | EventKind::OfferAnswered { .. }
            | EventKind::OrderEnded { .. }
            | EventKind::SlotsReserved { .. }
            | EventKind::FindingPosted(_)
            | EventKind::SlotReleased { .. }
            | EventKind::ScheduleChanged { .. }
            | EventKind::Unreadable { .. } => None,
        }
    }
}
