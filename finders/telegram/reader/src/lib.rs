pub mod ad_reader;
pub mod categories;
pub mod order_reader;

use llm::LlmError;
use telegram_actions::reader::ReaderError;

pub fn reader_error(error: LlmError) -> ReaderError {
    match error {
        LlmError::Unavailable { reason } => ReaderError::Unavailable { reason },
        LlmError::Declined { explanation } => ReaderError::Declined {
            reason: explanation,
        },
        LlmError::Unusable { reason } => ReaderError::Unusable { reason },
    }
}
