use broker_domain::schedule::ScheduleError;

use crate::api_error::{ApiError, ErrorCode};
use crate::wire::wire_duration;

impl From<ScheduleError> for ApiError {
    fn from(error: ScheduleError) -> Self {
        let message = error.to_string();

        match error {
            ScheduleError::NotOwner { .. } => ApiError::new(ErrorCode::NotOwner, message),
            ScheduleError::Ended(_) => ApiError::new(ErrorCode::ScheduleEnded, message),
            ScheduleError::ActiveForTooShort(active_for) => ApiError::new(
                ErrorCode::Invalid,
                format!(
                    "active_for must be at least PT1M, not {}",
                    wire_duration(active_for)
                ),
            ),
            ScheduleError::NeverFires(_) => ApiError::new(ErrorCode::Invalid, message),
        }
    }
}
