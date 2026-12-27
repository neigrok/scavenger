use axum::Json;
use axum::extract::State;
use broker_actions::slots::list_known_files::ListKnownFiles;

use crate::api_error::ApiError;
use crate::identity::Caller;
use crate::inputs::JsonBody;
use crate::router::ApiState;
use crate::slots::schemas::{KnownFilesAsOfOut, KnownFilesIn};

// a read, though a POST: fingerprints stay out of addresses
pub async fn post_known_files(
    State(state): State<ApiState>,
    caller: Caller,
    body: JsonBody,
) -> Result<Json<KnownFilesAsOfOut>, ApiError> {
    let sent: KnownFilesIn = body.read()?;
    let fingerprints = sent.fingerprints()?;

    let known = ListKnownFiles::new(state.store()).run(caller.id(), &fingerprints).await?;

    Ok(Json(KnownFilesAsOfOut::from(known)))
}
