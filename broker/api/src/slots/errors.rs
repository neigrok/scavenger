use broker_domain::slot::{SlotError, SlotState};
use serde_json::json;

use crate::api_error::{ApiError, ErrorCode};

impl From<SlotError> for ApiError {
    fn from(error: SlotError) -> Self {
        let message = error.to_string();

        match error {
            SlotError::NotHolder { holder, .. } => ApiError::new(ErrorCode::NotHolder, message)
                .with_detail("holder", json!(holder.as_str())),
            SlotError::NotOpen { state, .. } => {
                let code = match state {
                    SlotState::Ready => ErrorCode::SlotReady,
                    SlotState::Released => ErrorCode::SlotReleased,
                    SlotState::Expired => ErrorCode::SlotExpired,
                    SlotState::Open => unreachable!("an open slot takes files"),
                };

                ApiError::new(code, message).with_detail("state", json!(state.name()))
            }
            SlotError::Name(_)
            | SlotError::FolderClash { .. }
            | SlotError::Full { .. }
            | SlotError::NoFiles { .. }
            | SlotError::RoleForMissingFile { .. }
            | SlotError::UnknownFile { .. }
            | SlotError::RoleTwice { .. }
            | SlotError::Envelope(_) => ApiError::new(ErrorCode::Invalid, message),
        }
    }
}
