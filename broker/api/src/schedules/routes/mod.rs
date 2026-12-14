mod delete_schedule;
mod get_schedule;
mod get_schedules;
mod post_schedule_pause;
mod post_schedule_resume;
mod post_schedule_run;
mod put_schedule;

use axum::Router;
use axum::routing::{get, post};

use crate::router::ApiState;

pub fn routes() -> Router<ApiState> {
    Router::new()
        .route("/schedules", get(get_schedules::get_schedules))
        .route(
            "/schedules/{id}",
            get(get_schedule::get_schedule)
                .put(put_schedule::put_schedule)
                .delete(delete_schedule::delete_schedule),
        )
        .route(
            "/schedules/{id}/pause",
            post(post_schedule_pause::post_schedule_pause),
        )
        .route(
            "/schedules/{id}/resume",
            post(post_schedule_resume::post_schedule_resume),
        )
        .route(
            "/schedules/{id}/run",
            post(post_schedule_run::post_schedule_run),
        )
}
