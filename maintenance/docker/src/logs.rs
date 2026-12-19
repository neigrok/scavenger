use maintenance_domain::watch::{Level, Sighting};
use serde::Deserialize;
use serde_json::Value;

// a container's log stream, read without a terminal: frames each headed by 8 bytes, the last 4 its length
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
    pub fn lines(&mut self, chunk: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(chunk);
        let mut lines = Vec::new();

        while let Some(length) = self.pending.get(4..Self::HEADER) {
            let length = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
            if self.pending.len() < Self::HEADER + length {
                break;
            }

            let frame =
                self.pending.drain(..Self::HEADER + length).skip(Self::HEADER).collect::<Vec<_>>();
            for byte in frame {
                match byte {
                    b'\n' => {
                        lines.push(String::from_utf8_lossy(&self.line).into_owned());
                        self.line.clear();
                    }
                    other => self.line.push(other),
                }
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
    use super::*;

    #[test]
    fn a_line_is_read_whole_across_frames_and_chunks_and_only_warnings_and_errors_are_sightings() {
        let framed = |text: &str| {
            let mut frame = vec![1, 0, 0, 0];
            frame.extend_from_slice(&(text.len() as u32).to_be_bytes());
            frame.extend_from_slice(text.as_bytes());
            frame
        };
        let warned = r#"{"level":"WARN","message":"the latest check failed","error":"a captcha"}"#;
        let informed = r#"{"level":"INFO","message":"looked through"}"#;
        let mut stream = framed(&format!("{}\n{}", informed, &warned[..20]));
        stream.extend(framed(&format!("{}\n", &warned[20..])));

        let mut logs = LogStream::new();
        let first = logs.lines(&stream[..10]);
        let rest = logs.lines(&stream[10..]);
        let sightings =
            rest.iter().filter_map(|line| logged("carswitch", line)).collect::<Vec<_>>();

        assert_eq!(first, Vec::<String>::new());
        assert_eq!(rest, [informed, warned]);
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
