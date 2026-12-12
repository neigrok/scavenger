use axum::Json;
use axum::extract::{Path, State};
use broker_actions::slots::upload_file::{UploadFile, UploadFileError};

use crate::api_error::{ApiError, ErrorCode};
use crate::identity::FinderCaller;
use crate::inputs::FileBody;
use crate::orders::schemas::parsed_order_id;
use crate::router::ApiState;
use crate::slots::schemas::{FileAsOfOut, parsed_slot_number};

pub async fn put_slot_file(
    State(state): State<ApiState>,
    finder: FinderCaller,
    Path((id, n, name)): Path<(String, String, String)>,
    mut body: FileBody,
) -> Result<Json<FileAsOfOut>, ApiError> {
    let (Some(order_id), Some(n)) = (parsed_order_id(&id), parsed_slot_number(&n)) else {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("order {id} has no slot {n}"),
        ));
    };

    let media_type = body.media_type().to_string();
    let uploaded = UploadFile::new(state.store(), state.files())
        .run(
            finder.client().id(),
            order_id,
            n,
            &name,
            media_type,
            &mut body,
        )
        .await?;

    Ok(Json(FileAsOfOut::from(uploaded)))
}

impl From<UploadFileError> for ApiError {
    fn from(error: UploadFileError) -> Self {
        let message = error.to_string();

        match error {
            UploadFileError::UnknownSlot { .. } => ApiError::new(ErrorCode::NotFound, message),
            UploadFileError::Refused(refused) => ApiError::from(refused),
            UploadFileError::Body(_) => ApiError::new(ErrorCode::BadRequest, message),
            UploadFileError::Files(error) => ApiError::from(error),
            UploadFileError::Store(error) => ApiError::from(error),
        }
    }
}
