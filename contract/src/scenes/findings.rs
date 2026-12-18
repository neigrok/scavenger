use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::broker::{Broker, Payload};
use crate::cast::{FIRST_OWNER, FIRST_TAKER, SECOND_TAKER};
use crate::checks::{ensure_equal, sha256_hex};
use crate::errors::ContractError;
use crate::event_log::Logged;
use crate::ledger::Ledger;

pub fn play(broker: &Broker, ledger: &mut Ledger, order: &str) -> Result<(), ContractError> {
    let owner = broker.counterparty(FIRST_OWNER)?;
    let first = broker.counterparty(FIRST_TAKER)?;
    let second = broker.counterparty(SECOND_TAKER)?;
    let slots = format!("/orders/{order}/slots");

    let step = "the counterparty that said no can't reserve slots";
    let reservation = json!({"id": Uuid::new_v4().to_string(), "count": 1});
    let refusal =
        second.post(step, &slots, Payload::Json(reservation))?.refused(409, "needs_yes")?;
    ensure_equal(step, Some("no"), refusal["answer"].as_str())?;

    let step = "the counterparty that said yes reserves two slots";
    let reservation = json!({"id": Uuid::new_v4().to_string(), "count": 2});
    let reserved = first.post(step, &slots, Payload::Json(reservation))?.checked(201)?;
    ensure_equal(step, json!([1, 2]), reserved["numbers"].clone())?;
    ledger.expect(Logged::SlotsReserved {
        order: order.to_string(),
        counterparty: FIRST_TAKER.to_string(),
        numbers: vec![1, 2],
    });

    let step = "it uploads a page and two photos into the first slot";
    let page = b"<html><body>Big red bicycle, 100 AED</body></html>".as_slice();
    let first_photo = b"\xff\xd8 the big red bicycle from the front".as_slice();
    let second_photo = b"\xff\xd8 the big red bicycle from the side".as_slice();
    let files = [
        ("page.html", "text/html", page),
        ("photos/1.jpg", "image/jpeg", first_photo),
        ("photos/2.jpg", "image/jpeg", second_photo),
    ];
    for (name, media_type, bytes) in files {
        let path = format!("{slots}/1/files/{name}");
        let stored = first.put(step, &path, Payload::File { media_type, bytes })?.checked(200)?;
        ensure_equal(
            step,
            Some(sha256_hex(bytes).as_str()),
            stored["file"]["sha256"].as_str(),
        )?;
    }

    let step = "it marks the first slot ready";
    let envelope = json!({
        "observed_at": OffsetDateTime::now_utc().format(&Rfc3339)?,
        "title": "Big red bicycle, 100 AED",
        "url": "https://example.com/ads/1",
        "ref": "ad-1",
        "roles": {"page.html": "page", "photos/1.jpg": "photo", "photos/2.jpg": "photo"},
    });
    let ready =
        first.post(step, &format!("{slots}/1/ready"), Payload::Json(envelope))?.checked(200)?;
    ensure_equal(step, Some("ready"), ready["slot"]["state"].as_str())?;
    ledger.expect(Logged::FindingPosted {
        order: order.to_string(),
        n: 1,
    });

    let step = "the owner finds it and downloads a photo as it was uploaded";
    let findings = owner.get(step, &format!("/findings?order={order}"))?.checked(200)?;
    let items = findings["items"].as_array().cloned().unwrap_or_default();
    let numbers: Vec<Option<u64>> = items.iter().map(|finding| finding["n"].as_u64()).collect();
    ensure_equal(step, vec![Some(1)], numbers)?;
    let downloaded = owner.get(step, &format!("{slots}/1/files/photos/1.jpg"))?.file()?;
    ensure_equal(step, first_photo, downloaded.as_slice())?;

    let step = "the counterparty releases the second slot";
    let released = first.post(step, &format!("{slots}/2/release"), Payload::Empty)?.checked(200)?;
    ensure_equal(step, Some("released"), released["slot"]["state"].as_str())?;
    ledger.expect(Logged::SlotReleased {
        order: order.to_string(),
        n: 2,
    });

    Ok(())
}
