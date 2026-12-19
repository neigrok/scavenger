use serde::Deserialize;

use crate::api_error::{ApiError, ErrorCode};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteIn {
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeIn {
    pub link: String,
    pub caption: String,
}

// Telegram holds 4,096 characters in a message and 1,024 under a photo; the client's name heads each
pub fn fitting(field: &str, text: &str, most: usize) -> Result<(), ApiError> {
    let length = text.chars().count();
    if text.trim().is_empty() || length > most {
        return Err(ApiError::new(
            ErrorCode::Invalid,
            format!("{field} is 1 to {most} characters, and it is {length}"),
        ));
    }

    Ok(())
}
