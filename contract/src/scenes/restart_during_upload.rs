use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::broker::{Broker, Payload};
use crate::cast::LATE_TAKER;
use crate::checks::{ensure_equal, sha256_hex, wait_for};
use crate::compose::Compose;
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

struct StalledBody {
    sent: usize,
    stall_at: usize,
    length: usize,
    stalled: Option<Sender<()>>,
    resume: Receiver<()>,
}

impl Read for StalledBody {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.sent >= self.stall_at
            && let Some(stalled) = self.stalled.take()
        {
            stalled.send(()).ok();
            self.resume.recv().ok();
        }

        let chunk = buffer.len().min(64 * 1024).min(self.length - self.sent);
        buffer[..chunk].fill(b'x');
        self.sent += chunk;

        Ok(chunk)
    }
}

pub fn play(
    broker: &Broker,
    compose: &Compose,
    ledger: &mut Ledger,
    order: &str,
    n: u64,
) -> Result<(), ContractError> {
    let late = broker.counterparty(LATE_TAKER)?;
    let slot = format!("/orders/{order}/slots/{n}");
    let photo = format!("{slot}/files/photo.jpg");
    let first_photo = b"\xff\xd8 the big red bicycle, first shot".as_slice();
    let second_photo = b"\xff\xd8 the big red bicycle, second shot".as_slice();

    let step = "a counterparty uploads a photo";
    let file = Payload::File {
        media_type: "image/jpeg",
        bytes: first_photo,
    };
    late.put(step, &photo, file)?.checked(200)?;

    let step = "the broker restarts while the counterparty streams a replacement for that photo";
    let (stalled, stall) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    let body = StalledBody {
        sent: 0,
        stall_at: 32 * 1024 * 1024,
        length: 64 * 1024 * 1024,
        stalled: Some(stalled),
        resume: resumed,
    };
    let (restarted, uploaded) = thread::scope(|scope| {
        let upload = scope.spawn(|| {
            let mut body = body;
            late.upload_cut_off(step, &photo, "image/jpeg", &mut body)
        });

        let restarted = match stall.recv() {
            Ok(()) => {
                thread::sleep(Duration::from_secs(2));
                compose.restart_broker(step)
            }
            Err(_) => Err(ContractError::broken(
                step,
                "the replacement still streaming at the restart".to_string(),
                "it ended before 32 MiB, more than socket buffers hold".to_string(),
            )),
        };
        resume.send(()).ok();

        (restarted, upload.join())
    });
    restarted?;
    match uploaded {
        Ok(Err(ContractError::Failed { .. })) => {}
        Ok(Err(other)) => return Err(other),
        Ok(Ok(reply)) => {
            return Err(ContractError::broken(
                step,
                "the replacement cut off without a reply".to_string(),
                format!("{} {}", reply.status(), reply.json()?),
            ));
        }
        Err(_) => {
            return Err(ContractError::broken(
                step,
                "the upload to end".to_string(),
                "its thread panicked".to_string(),
            ));
        }
    }

    wait_for(
        step,
        Duration::from_secs(60),
        "the broker to answer /health",
        || Ok(broker.healthy().then_some(())),
    )?;

    let step = "after the restart the slot still holds the first photo, untouched";
    let read = late.get(step, &slot)?.checked(200)?;
    let files = read["slot"]["files"].as_array().cloned().unwrap_or_default();
    let kept: Vec<(Option<&str>, Option<&str>)> =
        files.iter().map(|file| (file["name"].as_str(), file["sha256"].as_str())).collect();
    let first_sha256 = sha256_hex(first_photo);
    ensure_equal(
        step,
        vec![(Some("photo.jpg"), Some(first_sha256.as_str()))],
        kept,
    )?;

    let step = "the counterparty uploads the replacement again and marks the slot ready";
    let file = Payload::File {
        media_type: "image/jpeg",
        bytes: second_photo,
    };
    let stored = late.put(step, &photo, file)?.checked(200)?;
    ensure_equal(
        step,
        Some(sha256_hex(second_photo).as_str()),
        stored["file"]["sha256"].as_str(),
    )?;
    let envelope = json!({
        "observed_at": OffsetDateTime::now_utc().format(&Rfc3339)?,
        "title": "Big red bicycle, 90 AED",
        "roles": {"photo.jpg": "photo"},
    });
    late.post(step, &format!("{slot}/ready"), Payload::Json(envelope))?.checked(200)?;
    ledger.expect(Logged::FindingPosted {
        order: order.to_string(),
        n,
    });

    Ok(())
}
