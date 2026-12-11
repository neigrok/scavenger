# Order broker

Status: **draft for approval**, v6, 2026-12-12. It is v5 (2026-12-11) with the owner's rulings R-1 to R-25
and the fixes from an independent review; §12 lists each one and where it lands.
The broker is written in Rust. This spec is language-neutral: every message is JSON over HTTP.

```
 seekers ──►  BROKER  ◄── finders
 (judge)        ▲          (look)
                │
            scheduler  (inside the broker: publishes recurring orders)
```

A **seeker** publishes an **order** without knowing who will serve it. The order is **active** until a time
the seeker sets. While it is active, the broker **offers** it to every **finder**, and each finder
**answers** once: yes, it will look, or no, with a reason. A finder that said yes delivers what it finds
through **slots**: it reserves numbered slots, uploads files into them at its own pace, and marks each one
**ready**. A ready slot is a **finding**, sealed and kept forever.

When the active period ends, or the seeker cancels, the order **closes**: its open slots expire, and nothing
about it changes again. No order hangs.

For data wanted periodically, a **schedule** publishes a new order on a cron, cancelling the previous one.
Everyone can read everything.

---

## 1. Scope

**The broker's job:** orders, offers and answers, the active period, slots, findings and their files,
schedules, the event log, the API and storage. This spec is the broker and its scheduler. Seekers, finders
and the web UI live beside it in the same repository and reach it only through this API (R-1, R-4, R-24).

**Not the broker's problem:**
- **Finders:** how, where, how often and how well they look. How they cope with too many offers. Whether
  they miss a couch because the order said sofa. Silence is recorded: an offer nobody answered stays
  unanswered.
- **Seekers:** how they judge, rank and act on findings. How they recognise something they've already
  seen, including across the orders of one schedule.
- **Content:** the broker never interprets an order's content or a finding's files. It reads only ids,
  identities, times, envelopes and links between objects.
- **Money:** the broker neither limits nor records what anyone spends (R-14).

---

## 2. Concepts

| Term | Meaning |
|---|---|
| **Seeker** | A bot that publishes orders for what it wants, and judges the findings that come back. |
| **Finder** | A bot that looks for what an order wants, and delivers findings into slots. |
| **Client** | Any caller, seeker or finder, known by its bearer token. |
| **Order** | What a seeker wants. Immutable once published. Active from publishing until `active_until`, unless its seeker cancels it earlier. Once closed, nothing about it changes. |
| **Audience** | The finders an order is offered to: those registered when it is published, plus any that register while it is active. Exactly the finders with an offer on it. |
| **Offer** | One order offered to one finder, and that finder's answer: yes or no, given once. |
| **Slot** | A numbered place on an order that a finder reserves, fills with files, then marks ready. |
| **Finding** | A ready slot: its files as found, plus the envelope the finder sent with ready. Sealed for good. |
| **Schedule** | A recurring request: an order's content, a cron, and how long each order stays active. |
| **Event** | An entry in the broker's single global log, readable by every client. |

---

## 3. Guarantees

1. **Every order closes**: at `active_until`, or earlier if its seeker cancels it. An order whose
   `active_until` has passed is closed, whether or not the broker has written its end yet. A closed order
   never changes: no answer, reservation, upload, ready, release or cancel is accepted on it (R-13). Its
   slots close with it: a slot not marked ready expires, and its files are deleted (R-15). An order with
   nobody in its audience still closes.
2. **One action is atomic** (R-8). A request applies whole or not at all. Reserving several slots is one
   action; so is ending an order with its slots, and a schedule's run that cancels one order and publishes
   the next.
3. **Idempotent writes.** An order and a reservation of slots carry a client-chosen id. Sending one again
   returns the object as it is now and changes nothing; the same id with a different body is refused (R-6).
   A schedule's id is in its path: `PUT /schedules/{id}` creates it or changes it. Every other write is safe
   to repeat too: §8.4 gives each one's answer to a repeat.
4. **One ordered event log, at least once.** Every client reads the same global log after its own cursor.
   Nothing is lost across broker restarts or client downtime.
5. **Transparency.** Everyone can read everything: every order, offer, slot, finding, file, schedule and
   event. The one exception: a slot's files can't be downloaded until it is ready. Writes are tied to
   identity: a finder answers and delivers only for itself, and only the seeker that owns an order or
   schedule can cancel or change it.
6. **Durability.** All state survives a process crash and a clean restart, including when each order
   closes. Orders that closed while the broker was down are ended on startup. Findings, their files and
   events are kept forever, and nothing is retracted (R-17). A write answered with success has been flushed
   to disk (§9), and no record ever refers to a file that isn't fully on disk.
7. **No interpretation.** Content, meaning an order's `content` and every file, is stored and returned
   untouched.

---

## 4. Wire format

### 4.1 Common types and rules

| Type | Format |
|---|---|
| id | UUID string, chosen by the client that creates the object. Compared case-insensitively; returned lower-case. |
| client id | string, taken from the caller's bearer token |
| time | RFC 3339 timestamp. Any offset is accepted; the broker returns UTC with milliseconds, e.g. `2026-12-11T14:07:00.000Z` |
| duration | ISO 8601 duration in days, hours, minutes and seconds, e.g. `PT3H`, `P1D`. No years or months. |
| slot number | integer from 1, counted per order |

- Fields marked *broker* are set by the broker; a client that sends them has them overwritten. Unknown
  top-level fields are rejected with `422`.
- Fields marked *content* may hold anything of the stated JSON type and are never read by the broker.
- A repeat is **identical** when every field the client sends equals what the broker holds: broker fields
  are left out, an absent optional field equals `null`, and ids compare ignoring case. `content` and
  `template` compare as parsed JSON: key order is ignored and numbers compare by value.
- The broker writes every field it returns, with `null` for one that isn't set.
- Size limits are in §9.

### 4.2 Order (seeker → broker)

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | id | yes | |
| `seeker` | client id | *broker* | the publisher |
| `published_at` | time | *broker* | |
| `active_until` | time | yes | must be in the future |
| `content` | object | yes | *content*: what is wanted, in whatever shape the bots agree on |
| `series` | id | *broker* | the schedule's id, when a schedule published it |
| `state` | `active` · `expired` · `cancelled` | *broker* | judged by the clock (§5.2) |
| `ended_at` | time | *broker* | `active_until` for an expired order, the time of the cancel for a cancelled one |

`content` is one opaque object (R-18). The broker checks only that it is a JSON object, stores the JSON text
as it arrived and returns it exactly so: key order, number formatting and all. The conventions bots share
for it are in [order-content.md](order-content.md).

```json
{
  "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
  "active_until": "2026-12-11T18:00:00Z",
  "content": { "category": "cars", "want": "Toyota Camry 2020, under 55,000 AED", "location": "Dubai" }
}
```

Orders can't be edited. To change one, its seeker cancels it and publishes another (R-23).

Reading an order, `GET /orders/{id}`, answers with
`{"order": …, "offers": […], "summary": …, "events_seq": …}`: the order, every offer on it (§4.7), and its
**summary**, an object of counts,
`{"answers": {"yes": 2, "no": 1, "none": 1}, "findings": 14, "slots_open": 3}`. If every finder said
no, the summary shows it, so the seeker knows the order was turned down rather than left hanging.

### 4.3 Answer (finder → broker)

`PUT /orders/{id}/answer`

| Field | Type | Required | Notes |
|---|---|---|---|
| `answer` | `yes` · `no` | yes | final: it never changes once given |
| `reason` | string | for `no` | free text, shown to seekers: why not, or anything worth saying with a yes (R-19) |
| `finder` | client id | *broker* | |
| `answered_at` | time | *broker* | |

```json
{ "answer": "no", "reason": "I only cover Abu Dhabi" }
```

- **One answer per offer, and it is final** (R-9). An offer is one order and one finder, so an answer needs
  no id of its own. Sending an identical answer again returns it and changes nothing; any other answer gets
  `409 answer_final`.
- Only a finder with an offer on the order may answer (`403 not_in_audience`, R-12), and only while the
  order is active (`409 order_not_active`).
- A yes is a promise to look, not a claim to have anything. Only a finder that answered yes can reserve
  slots.

### 4.4 Findings arrive in three phases: reserve, upload, ready

Collecting a finding's files can take long (a page, its photos, a PDF), so a finder delivers each finding
through a slot it reserves first (R-15). Every phase needs the order to be active.

1. **Reserve.** `POST /orders/{id}/slots` with `{"id": <reservation id>, "count": <1–1000>}`. A finder that
   answered yes gets `count` new slot numbers, the next ones of the order's counter (1, 2, 3… across all
   its finders), each an open slot it holds. All the numbers or none (R-8). A repeat of the reservation
   returns the same numbers, even after the order has closed (R-16).
2. **Upload.** `PUT /orders/{id}/slots/{n}/files/{name}` with the bytes as the body and the media type in
   `Content-Type`. A slot is a folder: any number of files, of any media type and size, streamed. Until the
   slot is ready, a file can be replaced (`PUT` again) or deleted (`DELETE`).
3. **Ready.** `POST /orders/{id}/slots/{n}/ready` with the envelope. The slot is sealed: it is now a
   finding, and `finding.posted` is written. Ready needs at least one file, and every role must name a file
   in the slot.

A finder that won't fill a slot **releases** it: `POST /orders/{id}/slots/{n}/release`. Its files are
deleted, and its number is never handed out again (R-16). Only the holder uploads into, readies or releases
a slot (`403 not_holder`).

When the order closes, every open slot expires and its files are deleted (R-15). Reads judge this by the
clock too: an open slot of a closed order reads as `expired`.

**Slot** (the broker's record)

| Field | Type | Notes |
|---|---|---|
| `order_id` | id | |
| `n` | slot number | never reused |
| `holder` | client id | the finder that reserved it |
| `reservation` | id | the reservation that made it |
| `state` | `open` · `ready` · `released` · `expired` | expired: still open when the order closed |
| `files` | list of file | |
| `reserved_at` | time | |
| `closed_at` | time | when it became ready, was released, or expired |
| `envelope` | envelope | once ready |
| `posted_seq` | integer | once ready: the `seq` of its `finding.posted` |

**File** (in a slot's list; every field set by the broker)

| Field | Type | Notes |
|---|---|---|
| `name` | string | its path within the slot, e.g. `photos/1.jpg` |
| `media_type` | string | as sent in `Content-Type`; `application/octet-stream` when none was sent |
| `size` | integer | bytes |
| `sha256` | string | 64 lowercase hex characters |
| `role` | string | from the envelope, once ready |

**Envelope** (sent with ready)

| Field | Type | Required | Notes |
|---|---|---|---|
| `observed_at` | time | yes | when the finder saw it |
| `title` | string | yes | one line, for lists |
| `url` | string | no | where it was found, if it has an address |
| `ref` | string | no | the finder's own id for the item, if it has one |
| `roles` | object | no | file name → role, free form: `page`, `record`, `message`, `photo`, `body` … |

**File names.** UTF-8 in NFC, made of segments separated by `/`. A segment is 1–255 bytes and a name at most
1024. No empty, `.` or `..` segment, no leading or trailing `/`, no backslash and no control character.
Names in one slot are unique ignoring case: uploading `Photo.jpg` into a slot that holds `photo.jpg`
replaces it and keeps the new spelling, and every lookup ignores case. No name is a folder of another:
`a.jpg` and `a.jpg/b` can't both exist.

**Rules**
- **Immutable once ready.** Seeing the same item again (a new price, say) means a new slot and a new finding
  with a new `observed_at`. The broker doesn't link the two. With `ref`, anyone can list every finding one
  finder posted for the same item, but deciding they're the same thing is the seekers' job.
- **No score.** Marking a slot ready is the finder's opinion that it matches.
- **Seen, not downloaded.** Until a slot is ready, everyone can see it, its holder, its state and its file
  list, but nobody can download its files: a file of an open slot gets `409 slot_not_ready`, and a file of a
  released or expired slot is gone (`404`). A half-finished finding is never read.
- **Uploads are checked before and after.** Before reading the body, the broker checks the path (`404`),
  the caller (`403 wrong_role`, `not_holder`), that the slot is open (`409 slot_*`; an open slot of a closed
  order is expired), the name's syntax (`422`) and the free disk (`507`). The body then streams to a
  temporary file, outside any transaction. When it is complete, one short step checks again that the slot
  is open, and checks the name against the slot's other files (a folder clash, `422`) and the count of
  files (`422`), then records it; otherwise the bytes are discarded. An incomplete body stores nothing and
  leaves an earlier file of that name untouched. Of two uploads of one name, the one recorded last wins.
  The answer carries the file's `size` and `sha256`.
- **A floor on free disk.** An upload that starts below a configured amount of free disk, or takes the disk
  below it while streaming, gets `507` and stores nothing, so the rest of the broker keeps working.

A listing page, as the calls a finder makes:

```
PUT  /orders/a2b9c3d4…/answer
     {"answer": "yes"}

POST /orders/a2b9c3d4…/slots
     {"id": "5d1e7a20-…", "count": 1}    → {"numbers": [7]}

PUT  /orders/a2b9c3d4…/slots/7/files/page.html      text/html
PUT  /orders/a2b9c3d4…/slots/7/files/record.json    application/json
PUT  /orders/a2b9c3d4…/slots/7/files/photo-1.jpg    image/jpeg
PUT  /orders/a2b9c3d4…/slots/7/files/offer.jsonld   application/ld+json

POST /orders/a2b9c3d4…/slots/7/ready
{
  "observed_at": "2026-12-11T14:07:00Z",
  "title": "Toyota Camry 2020 SE, 84,000 km",
  "url": "https://example.com/ad/123",
  "ref": "123",
  "roles": {
    "page.html": "page",
    "record.json": "record",
    "photo-1.jpg": "photo",
    "offer.jsonld": "body"
  }
}
```

A chat post: two files, no structured description:

```
PUT  /orders/c41e…/slots/3/files/message.txt   text/plain
     Selling Bugaboo Fox 3, used one year, 450 AED, pick-up JVC
PUT  /orders/c41e…/slots/3/files/photo.jpg     image/jpeg

POST /orders/c41e…/slots/3/ready
{
  "observed_at": "2026-12-11T15:20:00Z",
  "title": "Bugaboo Fox 3, 450 AED",
  "roles": { "message.txt": "message", "photo.jpg": "photo" }
}
```

#### 4.4.1 A structured description is just another file

A finder that has structured data for free (the page already embeds schema.org JSON-LD, or an API returns
clean fields) may upload it as one more file, with role `body`. The convention is a schema.org JSON-LD
`Offer`, with the item in `itemOffered` (`Car`, `Product`, `Apartment` …). Nothing is enforced and the broker
never reads it. Finders don't map data they don't already have in structured form: the files as found are
the source of truth.

### 4.5 Files are kept by the broker, forever

Files are stored in the broker because source URLs expire or sit behind the source's own access rules, while
findings are kept forever. Uploads are streamed, never held in memory, and have no size limit. Each file
lists its SHA-256, so anyone can check what they downloaded.

A file is served once its slot is ready, at `GET /orders/{id}/slots/{n}/files/{name}`, with its stored
`Content-Type` and with `Content-Security-Policy: sandbox`, `X-Content-Type-Options: nosniff` and
`Content-Disposition: attachment`, so a stored page can't run in the browser that opens it.

### 4.6 Finder registration (finder → broker)

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | client id | *broker* | from the caller's identity |
| `title` | string | yes | |
| `description` | string | no | for people; the broker never reads it |
| `registered_at` | time | *broker* | kept when the registration is updated |
| `state` | `registered` · `unregistered` | *broker* | |

- `PUT /finders/me` registers or updates; `DELETE /finders/me` unregisters.
- **Registering** gives the finder an unanswered offer on every active order it has none on, in the same
  step. No event announces these offers. Instead, the answer to `PUT /finders/me`, like `GET /finders/{id}`,
  lists `active_offers`, the ids of every active order the finder has an offer on, with the `events_seq` of
  that same moment. A finder that registers late, or restarts without its cursor, reads those orders and
  follows the log from `events_seq`, so it misses nothing in between (R-5).
- **Unregistering** stops new offers only. The finder's existing offers stay: it can still answer them and
  fill its slots until their orders close. Registering again keeps them too. A finder is never deleted.

### 4.7 Offer (the broker's record)

| Field | Type | Notes |
|---|---|---|
| `order_id` | id | |
| `finder` | client id | |
| `answer` | `yes` · `no` · `none` | `none` until the finder answers, and for good if it never does |
| `reason` | string | with the answer |
| `offered_at` | time | |
| `answered_at` | time | |
| `findings` | integer | its slots on this order that are ready |
| `slots_open` | integer | its slots on this order that are open; 0 once the order has closed |

---

## 5. Lifecycles

### 5.1 Offer

An offer starts with no answer. While the order is active, its finder answers it once, yes or no, and the
answer never changes. Only a yes lets the finder reserve slots. When the order closes, an unanswered offer
stays unanswered.

Read a row as "the offer has this answer, then this arrives":

| Answer now | `yes` | `no` | reserve slots | order closes |
|---|---|---|---|---|
| `none` | yes | no (with a reason) | `409 needs_yes` | stays `none` |
| `yes` | `200`, unchanged | `409 answer_final` | slots reserved | stays `yes` |
| `no` | `409 answer_final` | `200`, unchanged | `409 needs_yes` | stays `no` |

After the order has closed, every answer, reservation, upload, ready and release is refused; only a repeat
that changes nothing is still answered with `200`.

### 5.2 Order

```mermaid
stateDiagram-v2
    [*] --> active: published
    active --> expired: active_until passed
    active --> cancelled: its seeker cancels, or its schedule's next run
```

- **The clock decides.** An order is active while now < `active_until` and it isn't cancelled. The broker
  judges this by the wall clock as it handles each request, never by whether it has written the order's end
  yet: a request 1 ms after `active_until` finds the order closed, and every read shows it as `expired`.
- **Ending is one step.** The broker writes an order's end within about a second of `active_until`, or at
  startup if it was down. In one step, its open slots expire and `order.ended` is written with the order's
  final `state`, `ended_at` and summary. An expired order's `ended_at` is its `active_until`, however late
  the broker gets to it (R-13). The files of the expired slots are deleted once that step is written.
- **Cancel.** `POST /orders/{id}/cancel`, by the order's seeker. Cancelling a cancelled order changes nothing
  (`200`). Cancelling an expired one is refused (`409 order_not_active`), even before its end is written.

---

## 6. Scheduler

The scheduler is a module inside the broker (R-3). It shares the broker's database and publishes through
the same path as `POST /orders`, as the schedule's seeker, setting `series`.

**Schedule**

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | id | *path* | from `PUT /schedules/{id}`; not sent in the body |
| `seeker` | client id | *broker* | owns every order the schedule publishes |
| `template` | object | yes | the `content` of each order it publishes, checked as an order's would be |
| `cron` | string | yes | 5 fields, UTC (R-21) |
| `active_for` | duration | yes | at least `PT1M`; each order's `active_until` = run time + `active_for` |
| `state` | `running` · `paused` · `ended` | *broker* | |
| `current_order` | id | *broker* | the latest order it published |
| `last_error` | string | *broker* | why the latest run failed; `null` once a run succeeds |

**Runs**
- At each cron fire time of a running schedule there is one **run**, as one step (R-8, R-23): if
  `current_order` is still active, it is cancelled; a new order is published with the template as its
  content, `active_until` = run time + `active_for` and `series` = the schedule; and `current_order` points
  to it. In the log, the old order's `order.ended` comes before the new one's `order.published`, and a
  schedule never has two orders active at once.
- If the seeker already cancelled the last order by hand, the run just publishes.
- A run's **fire time** names it: the order id is the UUID v5 of the schedule's id and the fire time. A run
  that finds its order already there has already happened, so a crash in the middle of a run never
  publishes twice. Its **run time** is when it actually happens, and `active_until` counts from it.
- **Missed fire times** (the broker was stopped or its host asleep): one run for the latest missed fire time,
  on start or wake, never a burst. Fire times before a schedule was created, changed or resumed are never
  missed: it first runs at the next fire time after.
- A run that fails sets `last_error`, writes `schedule.changed`, and leaves the next fire time to try again.
- `active_for` may be longer than the time between runs: each order is then cancelled by the next run. It
  may be shorter: each order then expires on its own, and the schedule has no active order until the next
  run.

**Changes**
- `PUT /schedules/{id}` creates a schedule (`201`), or changes its `template`, `cron` and `active_for`
  (`200`), by its seeker only (`403 not_owner`). A change applies from the next run.
- **Pause:** no runs; the current order runs out on its own. **Resume:** runs again from the next fire time.
- **Delete:** the schedule ends. It never runs again, its current order runs out on its own, and it is kept,
  so its orders' `series` still resolve. An ended schedule can't be changed, paused or resumed
  (`409 schedule_ended`): a late retry never brings it back.

---

## 7. Events

One global, append-only log, kept forever. Every event has `seq` (an integer increasing across the whole
log; it identifies the event, R-20), `type`, `at` (when it was written) and `data`.

**Reading the log:** `GET /events?after=<seq>&types=<type,…>&log_id=<id>&limit=<n>`

```json
{
  "events": [
    { "seq": 41, "type": "order.published", "at": "2026-12-11T12:00:00.012Z", "data": { "…": "…" } }
  ],
  "next_after": 41,
  "log_id": "0f8e…"
}
```

- At least once, in `seq` order. A client keeps its own cursor and skips any `seq` it has already handled.
- **Long poll.** When nothing after the cursor matches, the request waits until a matching event is written
  or the timeout (§9) passes, then answers with what it has, possibly nothing.
- `next_after` is the cursor for the next call. It moves past events the type filter skipped, so a reader of
  rare types never rescans.
- `log_id` is made at random when the database is created. A cursor beyond the end of the log, or a
  `log_id` that isn't this database's, gets `409 cursor_unknown` carrying `last_seq` and `log_id`, so a bot
  whose cursor belongs to an older database notices.

| Event | `data` | Typical readers |
|---|---|---|
| `finder.registered` | the finder; written on registering and on every change | anyone |
| `finder.unregistered` | the finder | anyone |
| `order.published` | the order, with its audience: the offer | finders |
| `offer.answered` | `order_id`, `finder`, `answer`, `reason` | seekers |
| `slots.reserved` | `order_id`, `finder`, `reservation`, `numbers` | seekers |
| `finding.posted` | `order_id`, `n`, `finder`, the envelope, the file list, the order's `seeker` and `series` | seekers |
| `slot.released` | `order_id`, `n`, `finder` | seekers |
| `order.ended` | `order_id`, `state` (`expired` · `cancelled`), `ended_at`, the summary | everyone |
| `schedule.changed` | the schedule | anyone |

Uploads write no events. A slot's expiry is part of `order.ended`.

---

## 8. API (HTTP + JSON)

### 8.1 Identity

Every request carries a bearer token. The token gives the caller's client id and role: seeker or finder. A
missing or unknown token gets `401`. Reads are open to every client; writes are checked against role and
ownership.

### 8.2 Reads (everyone)

| Method | Path | Does |
|---|---|---|
| `GET` | `/events?after=&types=&log_id=&limit=` | the global log (§7) |
| `GET` | `/orders?state=&seeker=&series=&offset=&limit=` | orders, in publishing order |
| `GET` | `/orders/{id}` | the order, its offers and its summary (§4.2) |
| `GET` | `/orders/{id}/slots?state=&holder=&offset=&limit=` | an order's slots, by number |
| `GET` | `/orders/{id}/slots/{n}` | one slot, with its envelope once ready |
| `GET` | `/orders/{id}/slots/{n}/files/{name}` | a file, once its slot is ready (§4.5) |
| `GET` | `/findings?order=&series=&finder=&ref=&offset=&limit=` | findings across orders, in the order they became ready |
| `GET` | `/finders?state=&offset=&limit=` | finders, in registration order |
| `GET` | `/finders/{id}` | one finder, with `active_offers` and `events_seq` (§4.6) |
| `GET` | `/schedules?state=&seeker=&offset=&limit=` | schedules, in creation order |
| `GET` | `/schedules/{id}` | one schedule |

- **Lists** page by `offset` and `limit` (default and maximum in §9; a larger `limit` gets `422`) and answer
  with `{"items": […], "offset": …, "limit": …, "events_seq": …}`. The event log is not a list: it is a
  feed read by its `after` cursor (§7).
- **One thing** is answered under its own name, with `events_seq`: `{"slot": …, "events_seq": …}`,
  `{"finder": …, "active_offers": […], "events_seq": …}`, `{"schedule": …, "events_seq": …}`, and the
  order's shape in §4.2. A file download is its bytes alone.
- Every list has a fixed order by an immutable key, and only ever grows at its end: nothing is deleted.
  Paging a list filtered on fields that never change (an order's seeker or series; a finding's order,
  series, finder or ref) never skips or repeats an item. A filter on `state` serves views: an item that
  changes state between two pages can shift the pages.
- **`events_seq`**, on every JSON read, is the end of the event log at the moment of the read. Whatever
  changed after it is in the log after that `seq`, except a slot's files: uploads and file deletes write no
  events, so read the slot to see its files.
- A **finding** in a list is its slot, with the envelope, the file list and `posted_seq`, so a seeker can
  skip files it already has.

### 8.3 Writes

A write answers in the shape of the matching read (§8.2), with `events_seq`: `{"order": …}`, `{"offer": …}`,
`{"slot": …}`, `{"schedule": …}`, `{"finder": …, "active_offers": […]}`. A reservation answers
`{"numbers": […]}` and an upload `{"file": …}`.

**Seekers**

| Method | Path | Body | Does | Success |
|---|---|---|---|---|
| `POST` | `/orders` | order | publish | `201` order |
| `POST` | `/orders/{id}/cancel` | none | cancel one of its own orders | `200` order |
| `PUT` | `/schedules/{id}` | schedule | create a schedule, or change one of its own | `201` created, `200` changed |
| `POST` | `/schedules/{id}/pause` · `/resume` | none | pause or resume | `200` schedule |
| `DELETE` | `/schedules/{id}` | none | end it | `204` |

**Finders**

| Method | Path | Body | Does | Success |
|---|---|---|---|---|
| `PUT` | `/finders/me` | finder | register or update | `200` finder |
| `DELETE` | `/finders/me` | none | unregister | `204` |
| `PUT` | `/orders/{id}/answer` | answer | answer the offer, yes or no, once | `200` offer |
| `POST` | `/orders/{id}/slots` | reservation | reserve slots | `201` `{"numbers": […]}` |
| `PUT` | `/orders/{id}/slots/{n}/files/{name}` | bytes | upload or replace a file, until ready | `200` file |
| `DELETE` | `/orders/{id}/slots/{n}/files/{name}` | none | remove a file, until ready | `204` |
| `POST` | `/orders/{id}/slots/{n}/ready` | envelope | seal the slot: it becomes a finding | `200` slot |
| `POST` | `/orders/{id}/slots/{n}/release` | none | give up a slot that isn't ready | `200` slot |

### 8.4 Repeats

A request that would change nothing writes no event and answers as a success, with the object as it is now.

| Write | Changes nothing | Refused |
|---|---|---|
| `POST /orders` | same id, identical body: `200` | same id, another body: `409 id_conflict` |
| `POST /orders/{id}/slots` | same reservation id on the same order, identical body: `200`, the same numbers | same id with another body, or on another order: `409 id_conflict` |
| `PUT /schedules/{id}` | identical to the schedule as it is: `200`, even once ended | a change to an ended schedule: `409 schedule_ended` |
| `PUT /orders/{id}/answer` | identical answer: `200` | another answer: `409 answer_final` |
| `POST /orders/{id}/cancel` | already cancelled: `200` | expired: `409 order_not_active` |
| `POST …/slots/{n}/ready` | ready with an identical envelope: `200` | another envelope: `409 slot_ready`; released or expired: `409 slot_released` / `slot_expired` |
| `POST …/slots/{n}/release` | already released: `200` | ready or expired: `409 slot_ready` / `slot_expired` |
| `PUT …/files/{name}` | it replaces the file: `200` | the slot isn't open: `409 slot_ready` / `slot_released` / `slot_expired` |
| `DELETE …/files/{name}` | no such file in an open slot: `204` | the slot isn't open, file or no file: as above |
| `PUT /finders/me` | identical body while registered: `200`; while unregistered it registers again | |
| `DELETE /finders/me` | already unregistered, or never registered: `204` | |
| pause · resume · `DELETE /schedules/{id}` | already so: `200` · `200` · `204` | pause or resume of an ended schedule: `409 schedule_ended` |

Ids are unique per kind of object across all clients: an order id another seeker already used gets
`409 id_conflict`.

### 8.5 Errors

Every error has one body, `{"error": "<code>", "message": "<what was refused and why>"}`. A `409` about an
order or slot also carries its current `state`.

| Status | Code | When |
|---|---|---|
| `400` | `bad_request` | the body isn't JSON, or a query parameter can't be read |
| `401` | `unauthenticated` | no token, or an unknown one |
| `403` | `wrong_role` | a write the caller's role can't make |
| `403` | `not_owner` | a seeker changing another seeker's order or schedule |
| `403` | `not_in_audience` | a finder answering or reserving on an order it has no offer on (R-12) |
| `403` | `not_holder` | a finder writing to a slot another finder holds |
| `404` | `not_found` | the path names something unknown; for a file, only on `GET`, where a deleted file is unknown |
| `409` | `id_conflict` | the id is known: with another body, on another order, or for another client |
| `409` | `order_not_active` | an answer, reservation or cancel on a closed order |
| `409` | `answer_final` | an answer that differs from the one already given |
| `409` | `needs_yes` | a reservation by a finder that hasn't answered yes |
| `409` | `slot_ready` · `slot_released` · `slot_expired` | a write to a slot that is no longer open |
| `409` | `slot_not_ready` | a file of a slot that isn't ready yet |
| `409` | `schedule_ended` | a change to an ended schedule |
| `409` | `cursor_unknown` | an event cursor beyond the end of the log, or another database's `log_id` |
| `413` | `too_large` | a JSON body over its limit (§9) |
| `422` | `invalid` | a body that breaks a rule: unknown field, `active_until` in the past, a no without a reason, a bad file name, a ready with no files or with a role naming a missing file, a cron or duration that can't be read |
| `422` | `invalid` | a query parameter out of range, such as `limit` over its maximum |
| `507` | `disk_full` | an upload that starts below the free-disk floor, or would go below it |

**Order of checks:** `401`, then `400` and `413`. Then, for `POST /orders` or a reservation whose id is
already known, the answer at once: `200` or `409 id_conflict`, checking nothing else. Then `404`, `403`, a
repeat that changes nothing (`200`), `409`, `422`, `507`. When several `409`s apply, a closed order comes
first: `order_not_active` before `answer_final` or `needs_yes`. A write to a slot answers with the slot's
state, and an open slot of a closed order is expired. Uploads add the check made when the body is complete
(§4.4).

---

## 9. Implementation

- Rust, one binary (`broker`), one SQLite database in WAL mode: one writer connection behind a queue and
  a pool of readers. Tables: `finders`, `orders`, `offers`, `reservations`, `slots`, `slot_files`, `events`,
  `schedules`. A finding is a ready slot: `slots` keeps the envelope in columns, indexed for the finding
  filters, with the `seq` of its `finding.posted`. Each order holds its next slot number, and its `content`
  as the JSON text it arrived as. A repeat is compared with what is stored (§4.1).
- Files live on disk in their slot's own folder, `files/<order>/<n>/<file id>`; slots share no bytes.
  Names live only in `slot_files` and never reach the disk, so the disk's own rules about case don't
  matter. An upload is streamed to a temporary file, fsynced, and renamed into place before its row is
  written.
- Each state change and its events are written in one transaction (an outbox), so a client never sees an
  event for a change that didn't happen, or the reverse.
- **The clock.** Every write reads the wall clock once, and first ends every order whose `active_until` has
  passed, earliest first, before applying its request. A tick about every second does the same with no
  request, and runs the schedules that are due. Nothing waits on a long timer: the host may sleep (a
  laptop does), and a monotonic clock stops while it does. On wake the next tick catches up.
- Files of expired and released slots are deleted after the transaction that closed them commits. On start,
  the broker removes any that a crash left behind.
- `synchronous=FULL`: a commit is flushed to disk before it is answered. On a Mac, Docker's VM sits between
  the broker and the disk; what a power loss does there is the host's risk, as is the lack of backups (R-7).
- Clients and their tokens come from `clients.toml`, mounted into the broker's container (client id, role,
  token), read at start. No sign-up flow. Tokens are compared in constant time and never logged.
- It runs in a container started by `infra/compose.yaml`, anywhere Docker runs (R-25). Its port is
  published on the host's 127.0.0.1 only; bots and the UI reach it on compose's own network. The database
  and files live in a volume. No backups for now (R-7).

**Limits**

| What | Limit |
|---|---|
| a JSON request body, `content` and `template` included | 1 MiB |
| `title` | 300 bytes |
| `url` | 2048 bytes |
| `ref` | 256 bytes |
| `reason` | 2000 bytes |
| a file name | 1024 bytes; a segment 1–255 |
| a file | no limit |
| files in a slot | 1000 |
| slots in one reservation | 1–1000 |
| `limit` on a list | default 50, at most 500 |
| `limit` on the event log | default 100, at most 1000 |
| the event log's long poll | 30 s |
| the free-disk floor | 2 GiB, configurable |

---

## 10. Decisions

- Finders are black boxes. Silence is an unanswered offer; load is their problem.
- Seekers judge, and recognising "already seen" is their problem. Nothing flows from seekers to finders
  except the order, and findings carry no score.
- An order's content is one opaque object (R-18); the broker never interprets it.
- Orders are one-shot and immutable, active for a period set by the seeker. A finder answers each offer once,
  yes or no, while it is active (R-9).
- Recurring requests live in the scheduler: each run cancels the last order and publishes the next. There is
  no superseding (R-23), no long-running watch order and no amendment.
- No cost controls (R-14): the broker neither limits nor records what finders spend.
- All clients, seekers and finders, are our own bots.
- Everything is global and transparent: everyone reads everything. Only writes are tied to identity.
- Results are stored in the broker. A finding is a slot of files **as found**, any media type, filled while
  the order is active and sealed when ready (R-15). A structured description is one more file.
- Findings, their files and events are kept forever, and nothing is retracted (R-17). Files have no size
  limit.
- The broker is written in Rust; this spec stays language-neutral.

---

## 11. Open questions

None. v6 waits for the owner's approval.

---

## 12. Changes since v5

### 12.1 Rulings (owner, 2026-12-12)

| Ruling | Decision | Where |
|---|---|---|
| R-1 | This spec and its build are the broker and its scheduler. Seekers, finders and the UI are built beside it, separately (amended by R-24). | §1 |
| R-2 | The broker runs on this Mac, bound to 127.0.0.1. Amended by R-25: anywhere Docker runs, this Mac included. | §9 |
| R-3 | The scheduler is a module inside the broker, publishing as the schedule's seeker. | §6 |
| R-4 | No client library: bots and tests speak plain HTTP and JSON. | §8 |
| R-5 | A finder that registers late gets the active orders listed on registering, then follows the log. | §4.6 |
| R-6 | Same id, same body: the original, `200`. Same id, another body: `409`. | §3.3, §8.4 |
| R-7 | No backups for now. | §9 |
| R-8 | One action is the atomic boundary. Reserving a count of slots is one action. | §3.2 |
| R-9 | A finder answers each offer once, yes or no, and the answer is final. A no needs a reason. Reserving needs a yes. Replies (`accept`, `decline`, `done`), `outcome`, `note`, the promise and its end states `no_answer` and `unfinished` are gone. | §4.3, §4.7, §5.1 |
| R-10 | `order.settled` is cut. | §7 |
| R-11 | Withdrawn: it tuned the blob sweep, and blobs are gone. | |
| R-12 | A finder with no offer on an order gets `403` on an answer or a reservation. | §8.5 |
| R-13 | An order closes at `active_until`, however late the broker gets to it, and nothing about it changes after. | §3.1, §5.2 |
| R-14 | No cost controls: `spend_limit_usd`, `cost_usd`, `over_budget` and the money and decimal types are gone. | §1, §4 |
| R-15 | Findings arrive through slots: reserve, upload, ready. Every phase needs an active order; when it closes, unready slots expire with their files. Blobs and their sweep are gone. | §4.4, §4.5 |
| R-16 | A reservation id makes a repeat safe; files can change until ready; ready needs a file; a released slot's number is never reused. | §4.4 |
| R-17 | Nothing is retracted: a ready finding is never changed or removed. | §3.6 |
| R-18 | An order's content is one opaque `content` object, replacing `category`, `want`, `constraints`, `location`, `budget` and `extra`. Their conventions move to order-content.md. | §4.2 |
| R-19 | A reason is free text. | §4.3 |
| R-20 | Events have no `id`; `seq` identifies them. | §7 |
| R-21 | Schedules are cron only, in UTC; `every`, `starts_at` and `ends_at` are gone. | §6 |
| R-22 | The roles are seekers and finders, not consumers and producers. | throughout |
| R-23 | No superseding: orders end by expiry or cancel, and a schedule's run cancels its previous order. | §3, §4.2, §5.2, §6 |
| R-24 | One repository for every part: `broker/`, `finders/`, `seekers/`, `ui/`, `infra/`, `docs/`. Each bot picks its language; R-4 stands, so no part imports another's code. | §1, README |
| R-25 | Docker Compose starts everything anywhere Docker runs; it replaces launchd. | §9 |

### 12.2 Review fixes (independent review, 2026-12-12)

Numbered as on the Windmill node m0-write-spec-v6. The owner approves them with v6.

| Fix | What | Where |
|---|---|---|
| 1 | The wall clock decides whether an order is active, at every request; ends are written by each write and a tick. | §5.2, §9 |
| 2 | Idempotency checks the id first; "identical" is defined. | §4.1, §8.4, §8.5 |
| 3 | Every write without an id has a defined answer to a repeat. | §8.4 |
| 4 | Uploads are checked when they finish, outside any transaction. | §4.4 |
| 5 | Changed: lists page by offset and limit, as the project's API convention requires, over fixed orders that only grow; `events_seq` on every read. The review's keyset `after` isn't used. | §8.2 |
| 6 | Changed: a finder finds its orders through `active_offers` on registering or `GET /finders/{id}`, then their slots by holder. No `GET /slots` across orders. | §4.6, §8.2 |
| 7 | A free-disk floor: uploads get `507` below it. | §4.4, §9 |
| 8 | The event log's response, cursor errors and a table of each event's data. | §7 |
| 9 | One error body, with codes and an order of checks. | §8.5 |
| 10 | Read shapes: the order's `state` and `ended_at`, the summary as counts, the slot and file records. | §4.2, §4.4 |
| 11 | File-name rules and size limits. | §4.4, §9 |
| 12 | Unregistering stops new offers only; finders are never deleted. | §4.6 |
| 13 | Scheduler: one run for the latest missed fire time, run ids, failed runs, ended schedules, `PUT` to create. | §6 |
| 14 | A finding is a slot; `/findings` lists them across orders, by `posted_seq`. | §4.4, §8.2 |
| 15 | Durability as built: what a power loss can and can't lose. | §3.6, §9 |
| 16 | Files are served sandboxed, not sniffed, as attachments. | §4.5 |
| 17 | Formats: any offset in, UTC out; UUID case; durations without years or months. | §4.1 |
| 18 | Cut: the decimal, money and blob id types, and "a message bus could replace HTTP later". | §4.1, §9 |
