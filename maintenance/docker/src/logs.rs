use maintenance_domain::watch::{Level, Sighting};
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

// a line a container logged, and when it was whole
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    at: OffsetDateTime,
    text: String,
}

impl LogLine {
    pub fn new(at: OffsetDateTime, text: &str) -> Self {
        Self {
            at,
            text: text.to_owned(),
        }
    }

    pub fn at(&self) -> OffsetDateTime {
        self.at
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

// a container's log stream, read without a terminal: frames each headed by 8 bytes, the last 4 its length, then the
// time the engine took it and a space; a long line comes in several frames
#[derive(Debug, Default)]
pub struct LogStream {
    pending: Vec<u8>,
    line: Vec<u8>,
}

#[derive(Deserialize)]
struct LineIn {
    level: Option<String>,
    message: Option<String>,
    error: Option<Value>,
    reason: Option<Value>,
}

impl LogStream {
    const HEADER: usize = 8;

    pub fn new() -> Self {
        Self::default()
    }

    // the whole lines a chunk completes; the rest waits for the chunks after it
    pub fn lines(&mut self, chunk: &[u8]) -> Vec<LogLine> {
        self.pending.extend_from_slice(chunk);
        let mut lines = Vec::new();

        while let Some(length) = self.pending.get(4..Self::HEADER) {
            let length = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
            if self.pending.len() < Self::HEADER + length {
                break;
            }

            let frame =
                self.pending.drain(..Self::HEADER + length).skip(Self::HEADER).collect::<Vec<_>>();
            let Some(space) = frame.iter().position(|byte| *byte == b' ') else {
                continue;
            };
            let at = String::from_utf8_lossy(&frame[..space]);
            let Ok(at) = OffsetDateTime::parse(&at, &Rfc3339) else {
                continue;
            };

            self.line.extend_from_slice(&frame[space + 1..]);
            if let Some(whole) = self.line.strip_suffix(b"\n") {
                lines.push(LogLine::new(at, &String::from_utf8_lossy(whole)));
                self.line.clear();
            }
        }

        lines
    }
}

// a warning or an error a service logged, as every service logs: a JSON line with its level, message and error
pub fn logged(service: &str, line: &str) -> Option<Sighting> {
    let line = serde_json::from_str::<LineIn>(line).ok()?;

    let level = match line.level.as_deref() {
        Some("WARN") => Level::Warning,
        Some("ERROR") => Level::Error,
        Some(_) | None => return None,
    };
    let details = line.error.or(line.reason).map(|details| match details {
        Value::String(text) => text,
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::Array(_)
        | Value::Object(_)) => other.to_string(),
    });

    Some(Sighting::Logged {
        service: service.to_owned(),
        level,
        message: line.message.unwrap_or_else(|| "a line without a message".to_owned()),
        details,
    })
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_line_is_read_whole_across_frames_and_chunks_and_only_warnings_and_errors_are_sightings() {
        let framed = |at: &str, text: &str| {
            let stamped = format!("{at} {text}");
            let mut frame = vec![1, 0, 0, 0];
            frame.extend_from_slice(&(stamped.len() as u32).to_be_bytes());
            frame.extend_from_slice(stamped.as_bytes());
            frame
        };
        let warned = r#"{"level":"WARN","message":"the latest check failed","error":"a captcha"}"#;
        let informed = r#"{"level":"INFO","message":"looked through"}"#;
        let mut stream = framed("2026-01-01T10:00:00Z", &format!("{informed}\n"));
        stream.extend(framed("2026-01-01T10:00:01Z", &warned[..20]));
        stream.extend(framed(
            "2026-01-01T10:00:02Z",
            &format!("{}\n", &warned[20..]),
        ));

        let mut logs = LogStream::new();
        let first = logs.lines(&stream[..10]);
        let rest = logs.lines(&stream[10..]);
        let sightings =
            rest.iter().filter_map(|line| logged("carswitch", line.text())).collect::<Vec<_>>();

        assert_eq!(first, []);
        assert_eq!(
            rest,
            [
                LogLine::new(datetime!(2026-01-01 10:00:00 UTC), informed),
                LogLine::new(datetime!(2026-01-01 10:00:02 UTC), warned),
            ]
        );
        assert_eq!(
            sightings,
            [Sighting::Logged {
                service: "carswitch".to_owned(),
                level: Level::Warning,
                message: "the latest check failed".to_owned(),
                details: Some("a captcha".to_owned()),
            }]
        );
    }
}
