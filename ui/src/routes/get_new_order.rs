use axum::extract::State;
use maud::{Markup, html};

use crate::forms::publish_order_form::PublishFormIn;
use crate::ui::UiState;
use crate::views::orders::publish_page;

pub async fn get_new_order(State(state): State<UiState>) -> Markup {
    let form = PublishFormIn::new(state.new_ids().order_id());

    publish_page(state.broker().connection(), &form, html! {})
}
