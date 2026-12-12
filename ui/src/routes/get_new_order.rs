use axum::extract::State;
use maud::{Markup, html};

use crate::publish_form::PublishFormIn;
use crate::ui::UiState;
use crate::views::orders::publish_page;

pub async fn get_new_order(State(state): State<UiState>) -> Markup {
    let form = PublishFormIn::new(state.order_ids().new_order_id());

    publish_page(&form, html! {})
}
