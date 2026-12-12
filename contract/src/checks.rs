use std::fmt::Debug;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::errors::ContractError;

pub fn ensure_equal<T: PartialEq + Debug>(
    step: &str,
    wanted: T,
    got: T,
) -> Result<(), ContractError> {
    if wanted != got {
        return Err(ContractError::broken(
            step,
            format!("{wanted:?}"),
            format!("{got:?}"),
        ));
    }

    Ok(())
}

pub fn text(step: &str, body: &Value, pointer: &str) -> Result<String, ContractError> {
    let Some(text) = body.pointer(pointer).and_then(Value::as_str) else {
        return Err(ContractError::broken(
            step,
            format!("a string at {pointer}"),
            body.to_string(),
        ));
    };

    Ok(text.to_string())
}

pub fn number(step: &str, body: &Value, pointer: &str) -> Result<u64, ContractError> {
    let Some(number) = body.pointer(pointer).and_then(Value::as_u64) else {
        return Err(ContractError::broken(
            step,
            format!("a whole number at {pointer}"),
            body.to_string(),
        ));
    };

    Ok(number)
}

pub fn instant(step: &str, body: &Value, pointer: &str) -> Result<OffsetDateTime, ContractError> {
    let written = text(step, body, pointer)?;

    OffsetDateTime::parse(&written, &Rfc3339).map_err(|source| ContractError::UnreadableTime {
        text: written,
        source,
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn wait_for<T>(
    step: &str,
    patience: Duration,
    what: &str,
    mut probe: impl FnMut() -> Result<Option<T>, ContractError>,
) -> Result<T, ContractError> {
    let started = Instant::now();
    loop {
        if let Some(found) = probe()? {
            return Ok(found);
        }

        if started.elapsed() > patience {
            return Err(ContractError::TimedOut {
                step: step.to_string(),
                seconds: patience.as_secs(),
                what: what.to_string(),
            });
        }

        thread::sleep(Duration::from_secs(1));
    }
}
