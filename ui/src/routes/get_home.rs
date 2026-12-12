use axum::extract::State;
use maud::{Markup, html};

use crate::broker::BrokerError;
use crate::layout::{page, status};
use crate::ui::UiState;

pub async fn get_home(State(state): State<UiState>) -> Result<Markup, BrokerError> {
    let seq = state.broker().log_end().await?;

    let connection = state.connection();
    let body = html! {
        section.connection {
            h1 { "Connected" }
            dl {
                dt { "Broker" }
                dd { (connection.broker()) }
                dt { "Acts as" }
                dd { (connection.client()) }
                dt { "Log" }
                dd { "seq " (seq.value()) }
            }
        }
    };

    Ok(page("Connected", status(connection, seq), body))
}
