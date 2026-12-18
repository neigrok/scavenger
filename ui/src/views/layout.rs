use maud::{DOCTYPE, Markup, html};

use counterparty::placing::ids::Seq;
use counterparty::placing::port::Connection;

pub fn page(title: &str, status: Markup, body: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " · scavenger" }
                link rel="stylesheet" href="/assets/ui.css";
                script src="/assets/live.js" defer {}
            }
            body {
                header.masthead {
                    a.brand href="/" { "scavenger" }
                    nav {
                        a href="/" { "Findings" }
                        a href="/orders" { "Orders" }
                        a href="/schedules" { "Schedules" }
                        a href="/log" { "Log" }
                    }
                    (status)
                }
                main { (body) }
            }
        }
    }
}

pub fn connection_status(connection: &Connection) -> Markup {
    html! {
        p.status {
            span { "as " b { (connection.client().as_str()) } }
            span { (connection.broker()) }
        }
    }
}

pub fn read_status(connection: &Connection, seq: Seq) -> Markup {
    html! {
        p.status {
            span { "as " b { (connection.client().as_str()) } }
            span { (connection.broker()) }
            span { "seq " (seq.value()) }
        }
    }
}
