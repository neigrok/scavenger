use broker_domain::slot::{SlotFileError, SlotState};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};

impl From<SlotFileError> for ApiError {
    fn from(error: SlotFileError) -> Self {
        let message = error.to_string();

        match error {
            SlotFileError::NotHolder { holder, .. } => ApiError::new(ErrorCode::NotHolder, message)
                .with_detail("holder", json!(holder.as_str())),
            SlotFileError::NotOpen { state, .. } => {
                let code = match state {
                    SlotState::Ready => ErrorCode::SlotReady,
                    SlotState::Released => ErrorCode::SlotReleased,
                    SlotState::Expired => ErrorCode::SlotExpired,
                    SlotState::Open => unreachable!("an open slot takes files"),
                };

                ApiError::new(code, message).with_detail("state", json!(state.name()))
            }
            SlotFileError::Name(_)
            | SlotFileError::FolderClash { .. }
            | SlotFileError::Full { .. } => ApiError::new(ErrorCode::Invalid, message),
        }
    }
}
