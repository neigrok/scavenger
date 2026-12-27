# Order broker

The broker is written in Rust. This spec is language-neutral: every message is JSON over HTTP.

```
 counterparty ──► BROKER ◄── counterparties
 (places, judges)    ▲         (take, look)
                     │
                 scheduler  (inside the broker: publishes recurring orders)
```

Every client of the broker is a **counterparty**, and any of them may place orders and take them. A counterparty
publishes an **order** without knowing who will serve it, and **owns** it. The order is **active** until a time
the owner sets. While it is active, the broker **offers** it to every other **registered** counterparty, and each
**answers** once: yes, it will look, or no, with a reason. A counterparty that said yes delivers what it finds
through **slots**: it reserves numbered slots, uploads files into them at its own pace, and marks each one
**ready**. A ready slot is a **finding**, sealed and kept forever.

When the active period ends, or the owner cancels, the order **closes**: its open slots expire, and nothing
about it changes again. No order hangs.

For data wanted periodically, a **schedule** publishes a new order on a cron, cancelling the previous one.
Everyone can read everything.

---

## 1. Scope

**The broker's job:** orders, offers and answers, the active period, slots, findings and their files,
schedules, the event log, the API and storage. This spec is the broker and its scheduler. The counterparties
and the web UI live beside it in the same repository and reach it only through this API. The UI is one
counterparty among the others, `ui`, with no powers of its own: [ui.md](ui.md) is its spec.

**Not the broker's problem:**
- **Taking:** how, where, how often and how well a counterparty looks. How it copes with too many offers.
  Whether it misses a couch because the order said sofa. Silence is recorded: an offer nobody answered stays
  unanswered.
- **Placing:** how an owner judges, ranks and acts on findings. How it recognises something it has already
  seen, including across the orders of one schedule.
- **Content:** the broker never interprets an order's content or a finding's files. It reads only ids,
  identities, times, envelopes and links between objects.
- **Money:** the broker neither limits nor records what anyone spends.

---

## 2. Concepts

| Term | Meaning |
|---|---|
| **Counterparty** | Any client of the broker, a bot known by its bearer token. It publishes orders for what it wants and judges the findings they bring; once registered, it takes the orders offered to it: it looks for what they want and delivers findings into slots. |
| **Owner** | The counterparty that published an order, or made a schedule. |
| **Order** | What its owner wants. Immutable once published. Active from publishing until `active_until`, unless its owner cancels it earlier. Once closed, nothing about it changes. |
| **Serving** | An order its owner placed to work on another it took: it names that one in `serves` (§5.3). |
| **Audience** | The counterparties an order is offered to: those registered when it is published, plus any that register while it is active, never its owner. Exactly the counterparties with an offer on it. |
| **Offer** | One order offered to one counterparty, and that counterparty's answer: yes or no, given once. |
| **Slot** | A numbered place on an order that a counterparty reserves, fills with files, then marks ready. |
| **Finding** | A ready slot: its files as found, plus the envelope the counterparty sent with ready. Sealed for good. |
| **Schedule** | A recurring request: an order's content, a cron, and how long each order stays active. |
| **Event** | An entry in the broker's single global log, readable by every client. |

---

## 3. Guarantees

1. **Every order closes**: at `active_until`, or earlier if its owner cancels it. An order whose
   `active_until` has passed is closed, whether or not the broker has written its end yet. A closed order
   never changes: no answer, reservation, upload, ready, release or cancel is accepted on it. Its
   slots close with it: a slot not marked ready expires, and its files are deleted. An order with
   nobody in its audience still closes.
2. **One action is atomic**. A request applies whole or not at all. Reserving several slots is one
   action; so is ending an order with its slots, and a schedule's run that cancels one order and publishes
   the next.
3. **Idempotent writes.** An order and a reservation of slots carry a client-chosen id. Sending one again
   returns the object as it is now and changes nothing; the same id with a different body is refused.
   A schedule's id is in its path: `PUT /schedules/{id}` creates it or changes it. Every other write is safe
   to repeat too: §8.4 gives each one's answer to a repeat.
4. **One ordered event log, at least once.** Every client reads the same global log after its own cursor.
   Nothing is lost across broker restarts or client downtime.
5. **Transparency.** Everyone can read everything: every order, offer, slot, finding, file, schedule and
   event. The one exception: a slot's files can't be downloaded until it is ready. Writes are tied to
   identity: a counterparty answers and delivers only for itself, and only the owner of an order or schedule
   can cancel or change it.
6. **Durability.** All state survives a process crash and a clean restart, including when each order
   closes. Orders that closed while the broker was down are ended on startup. Findings, their files and
   events are kept forever, and nothing is retracted. A write answered with success has been flushed
   to disk (§9), and no record ever refers to a file that isn't fully on disk.
7. **No interpretation.** Content, meaning an order's `content` and every file, is stored and returned
   untouched.

---

## 4. Wire format

### 4.1 Common types and rules

| Type | Format |
|---|---|
| id | UUID string, chosen by the client that creates the object. Compared case-insensitively; returned lower-case. |
| client id | string, taken from the caller's bearer token: 1 to 64 characters of `a-z`, `0-9` and `-` |
| string | UTF-8 text without the NUL character (`\u0000`); `content` and `template` may hold any JSON |
| time | RFC 3339 timestamp. Any offset is accepted; the broker returns UTC with milliseconds, e.g. `2026-12-11T14:07:00.000Z` |
| duration | ISO 8601 duration in whole days, hours, minutes and seconds, e.g. `PT3H`, `P1D`. No years, months or weeks. Compared by length and returned in its shortest form: `PT180M` returns as `PT3H`. |
| slot number | integer from 1, counted per order |

- Fields marked *broker* are set by the broker; a client that sends them has them overwritten. Unknown
  top-level fields are rejected with `422`.
- Fields marked *content* may hold anything of the stated JSON type and are never read by the broker.
- A repeat is **identical** when every field the client sends equals what the broker holds: broker fields
  are left out, an absent optional field equals `null`, and ids compare ignoring case. `content` and
  `template` compare as parsed JSON: key order is ignored and numbers compare by value.
- The broker writes every field it returns, with `null` for one that isn't set.
- Size limits are in §9.

### 4.2 Order (owner → broker)

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | id | yes | |
| `owner` | client id | *broker* | the publisher |
| `published_at` | time | *broker* | |
| `active_until` | time | yes | must be in the future |
| `content` | object | yes | *content*: what is wanted, in whatever shape the bots agree on |
| `series` | id | *broker* | the schedule's id, when a schedule published it |
| `serves` | id | no | the order this one serves: one its owner said yes to (§5.3) |
| `state` | `active` · `expired` · `cancelled` | *broker* | judged by the clock (§5.2) |
| `ended_at` | time | *broker* | `active_until` for an expired order, the time of the cancel for a cancelled one |

`content` is one opaque object. The broker checks only that it is a JSON object, stores the JSON text
as it arrived and returns it exactly so: key order, number formatting and all. The conventions bots share
for it are in [order-content.md](order-content.md), and what a counterparty answers when one asks for a market, in
[market-orders.md](market-orders.md).

```json
{
  "id": "a2b9c3d4-5e6f-4a1b-8c2d-3e4f5a6b7c8d",
  "active_until": "2026-12-11T18:00:00Z",
  "content": { "category": "cars", "want": "Toyota Camry 2020, under 55,000 AED", "location": "Dubai" }
}
```

Orders can't be edited. To change one, its owner cancels it and publishes another.

Reading an order, `GET /orders/{id}`, answers with
`{"order": …, "offers": […], "summary": …, "events_seq": …}`: the order, every offer on it (§4.7), and its
**summary**, an object of counts,
`{"answers": {"yes": 2, "no": 1, "none": 1}, "findings": 14, "slots_open": 3}`. If every counterparty said
no, the summary shows it, so the owner knows the order was turned down rather than left hanging.

### 4.3 Answer (counterparty → broker)

`PUT /orders/{id}/answer`

| Field | Type | Required | Notes |
|---|---|---|---|
| `answer` | `yes` · `no` | yes | final: it never changes once given |
| `reason` | string | for `no` | free text, shown to owners: why not, or anything worth saying with a yes |
| `counterparty` | client id | *broker* | |
| `answered_at` | time | *broker* | |

```json
{ "answer": "no", "reason": "I only cover Abu Dhabi" }
```

- **One answer per offer, and it is final**. An offer is one order and one counterparty, so an answer needs
  no id of its own. Sending an identical answer again returns it and changes nothing; any other answer,
  even the same one with another reason, gets `409 answer_final`.
- Only a counterparty with an offer on the order may answer (`403 not_in_audience`), and only while the
  order is active (`409 order_not_active`).
- A yes is a promise to look, not a claim to have anything. Only a counterparty that answered yes can reserve
  slots.

**Looked.** `POST /orders/{id}/looked`, by a counterparty that answered yes, says it has looked through all its place has
for the order now. The offer keeps when, as `looked_at`, and `offer.looked` is written, so an owner knows that silence
means "nothing found" and not "still looking". It is said once: saying it again changes nothing. It ends nothing either:
the counterparty may go on looking, and deliver more, until the order closes.

A counterparty that can't get through, because its place turns it away or some of it can't be read, says so the same way, with
what it keeps missing:

```json
{ "missed": "noon.com answered 403" }
```

The offer keeps it as `missed`, beside the time, and `offer.looked` is written, so an owner knows not to wait for that
counterparty, and not to take its silence for "nothing found". The counterparty goes on trying. Once it gets through it says
`looked` with nothing missed, which empties `missed` and is written once more; from then on nothing changes it.

### 4.4 Findings arrive in three phases: reserve, upload, ready

Collecting a finding's files can take long (a page, its photos, a PDF), so a counterparty delivers each finding
through a slot it reserves first. Every phase needs the order to be active.

1. **Reserve.** `POST /orders/{id}/slots` with `{"id": <reservation id>, "count": <1–1000>}`. A counterparty that
   answered yes gets `count` new slot numbers, the next ones of the order's counter (1, 2, 3… across all
   its counterparties), each an open slot it holds. All the numbers or none. A repeat of the reservation
   returns the same numbers, even after the order has closed.
2. **Upload.** `PUT /orders/{id}/slots/{n}/files/{name}` with the bytes as the body and the media type in
   `Content-Type`. A slot is a folder: any number of files, of any media type and size, streamed. Until the
   slot is ready, a file can be replaced (`PUT` again) or deleted (`DELETE`).
3. **Ready.** `POST /orders/{id}/slots/{n}/ready` with the envelope. The slot is sealed: it is now a
   finding, and `finding.posted` is written. Ready needs at least one file, and every role must name a file
   in the slot, ignoring case, and no file twice. The title is one line.

A counterparty that won't fill a slot **releases** it: `POST /orders/{id}/slots/{n}/release`. Its files are
deleted, and its number is never handed out again. Only the holder uploads into, readies or releases
a slot (`403 not_holder`).

When the order closes, every open slot expires and its files are deleted. Reads judge this by the
clock too: an open slot of a closed order reads as `expired`.

**Slot** (the broker's record)

| Field | Type | Notes |
|---|---|---|
| `order_id` | id | |
| `n` | slot number | never reused |
| `holder` | client id | the counterparty that reserved it |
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
| `observed_at` | time | yes | when the counterparty saw it |
| `title` | string | yes | one line, for lists |
| `url` | string | no | where it was found, if it has an address |
| `ref` | string | no | the counterparty's own id for the item, if it has one |
| `roles` | object | no | file name → role, free form: `page`, `record`, `message`, `photo`, `body` …; each role goes onto its file, so the stored envelope holds the other fields |
| `fingerprint` | string | no | what the counterparty knows the whole finding by: 64 lowercase hex characters (below) |
| `fingerprints` | object | no | file name → what the counterparty knows that file by. A name the slot has no file of is filled with the file posted before under that fingerprint |

**Fingerprints.** A counterparty mostly finds what it found before. A fingerprint is a hash it makes of what it can see
without fetching the thing, so it can tell the broker, and itself, that nothing has to be fetched or sent again:

```
the finding     hash of what a list shows of it: title, price, place …
└─ its files
   └─ a photo   hash of its address
```

It asks from the top, and stops where the broker knows the answer:

1. **The finding is as it was**: `POST /orders/{id}/findings` posts the newest finding it posted under that fingerprint
   again, files and all, with a new `observed_at`. Owners get a finding like any other, in a slot of its own. When there
   is none, `404 fingerprint_unknown`.
2. **It changed**: `POST /files/known` says which of its files the broker has, with their media types. Those are named
   in `fingerprints` at ready, and only the others are uploaded.

A counterparty's fingerprints are compared with those of its own findings alone. The broker doesn't know what they are
made of, and never shows them. What a list doesn't show, such as an edited description, is found once something it does
show changes: what goes into the hash is the counterparty's choice.

**File names.** UTF-8 in NFC, made of segments separated by `/`. A segment is 1–255 bytes and a name at most
1024. No empty, `.` or `..` segment, no leading or trailing `/`, no backslash and no control character.
Names in one slot are unique ignoring case: uploading `Photo.jpg` into a slot that holds `photo.jpg`
replaces it and keeps the new spelling, and every lookup ignores case. No name is a folder of another:
`a.jpg` and `a.jpg/b` can't both exist.

**Rules**
- **Immutable once ready.** Seeing the same item again (a new price, say) means a new slot and a new finding
  with a new `observed_at`. The broker doesn't link the two. With `ref`, anyone can list every finding one
  counterparty posted for the same item, but deciding they're the same thing is the owners' job.
- **No score.** Marking a slot ready is the counterparty's opinion that it matches.
- **Seen, not downloaded.** Until a slot is ready, everyone can see it, its holder, its state and its file
  list, but nobody can download its files: a file of an open slot gets `409 slot_not_ready`, and a file of a
  released or expired slot is gone (`404`). A half-finished finding is never read.
- **Uploads are checked before and after.** Before reading the body, the broker checks the path (`404`),
  the caller (`403 not_holder`), that the slot is open (`409 slot_*`; an open slot of a closed
  order is expired), the name's syntax (`422`) and the free disk (`507`). The body then streams to a
  temporary file, outside any transaction. When it is complete, one short step checks again that the slot
  is open, and checks the name against the slot's other files (a folder clash, `422`) and the count of
  files (`422`), then records it; otherwise the bytes are discarded. An incomplete body stores nothing and
  leaves an earlier file of that name untouched. Of two uploads of one name, the one recorded last wins.
  The answer carries the file's `size` and `sha256`.
- **A floor on free disk.** An upload that starts below a configured amount of free disk, or takes the disk
  below it while streaming, gets `507` and stores nothing, so the rest of the broker keeps working.

A listing page, as the calls a counterparty makes:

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

A counterparty that has structured data for free (the page already embeds schema.org JSON-LD, or an API returns
clean fields) may upload it as one more file, with role `body`. The convention is a schema.org JSON-LD
`Offer`, with the item in `itemOffered` (`Car`, `Product`, `Apartment` …). Nothing is enforced and the broker
never reads it. Counterparties don't map data they don't already have in structured form: the files as found are
the source of truth.

One more file is for owners that compare what they are brought: `offer.json`, role `offer`, which every counterparty of
things on offer writes the same way ([offers.md](offers.md)).

### 4.5 Files are kept by the broker, forever

Files are stored in the broker because source URLs expire or sit behind the source's own access rules, while
findings are kept forever. Uploads are streamed, never held in memory, and have no size limit. Each file
lists its SHA-256, so anyone can check what they downloaded.

A file is served once its slot is ready, at `GET /orders/{id}/slots/{n}/files/{name}`, with its stored
`Content-Type` and with `Content-Security-Policy: sandbox`, `X-Content-Type-Options: nosniff` and
`Content-Disposition: attachment`, so a stored page can't run in the browser that opens it.

### 4.6 Registration (counterparty → broker)

A counterparty registers to take orders. One that only places them, like the UI, never registers, so it is
offered nothing.

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | client id | *broker* | from the caller's identity |
| `title` | string | yes | |
| `description` | string | no | for people; the broker never reads it |
| `registered_at` | time | *broker* | kept when the registration is updated |
| `state` | `registered` · `unregistered` | *broker* | |

- `PUT /counterparties/me` registers or updates; `DELETE /counterparties/me` unregisters.
- **Registering** gives the counterparty an unanswered offer on every active order it has none on, but its own, in
  the same step. No event announces these offers. Instead, the answer to `PUT /counterparties/me`, like `GET /counterparties/{id}`,
  lists `active_offers`, the ids of every active order the counterparty has an offer on, with the `events_seq` of
  that same moment. A counterparty that registers late, or restarts without its cursor, reads those orders and
  follows the log from `events_seq`, so it misses nothing in between.
- **Unregistering** stops new offers only. The counterparty's existing offers stay: it can still answer them and
  fill its slots until their orders close. Registering again keeps them too. A counterparty is never deleted.

### 4.7 Offer (the broker's record)

| Field | Type | Notes |
|---|---|---|
| `order_id` | id | |
| `counterparty` | client id | |
| `answer` | `yes` · `no` · `none` | `none` until the counterparty answers, and for good if it never does |
| `reason` | string | with the answer |
| `offered_at` | time | |
| `answered_at` | time | |
| `looked_at` | time | after a yes: when the counterparty had looked through all it has, or said that it keeps missing some of it (§4.3) |
| `missed` | string | what it keeps missing; `null` once it has looked through all of it |
| `findings` | integer | its slots on this order that are ready |
| `slots_open` | integer | its slots on this order that are open; 0 once the order has closed |

---

## 5. Lifecycles

### 5.1 Offer

An offer starts with no answer. While the order is active, its counterparty answers it once, yes or no, and the
answer never changes. Only a yes lets the counterparty reserve slots, and say that it has looked. When the order closes, an unanswered offer
stays unanswered.

Read a row as "the offer has this answer, then this arrives":

| Answer now | `yes` | `no` | `looked` | reserve slots | order closes |
|---|---|---|---|---|---|
| `none` | yes | no (with a reason) | `409 needs_yes` | `409 needs_yes` | stays `none` |
| `yes` | `200`, unchanged | `409 answer_final` | looked, or missing something until it has; `200`, unchanged, once it has | slots reserved | stays `yes` |
| `no` | `409 answer_final` | `200`, unchanged | `409 needs_yes` | `409 needs_yes` | stays `no` |

After the order has closed, every answer, `looked`, reservation, upload, ready and release is refused; only a repeat
that changes nothing is still answered with `200`.

### 5.2 Order

```mermaid
stateDiagram-v2
    [*] --> active: published
    active --> expired: active_until passed
    active --> cancelled: its owner cancels, or its schedule's next run
```

- **The clock decides.** An order is active while now < `active_until` and it isn't cancelled. The broker
  judges this by the wall clock as it handles each request, never by whether it has written the order's end
  yet: a request 1 ms after `active_until` finds the order closed, and every read shows it as `expired`.
- **Ending is one step.** The broker writes an order's end within about a second of `active_until`, or at
  startup if it was down. In one step, its open slots expire and `order.ended` is written with the order's
  final `state`, `ended_at` and summary. An expired order's `ended_at` is its `active_until`, however late
  the broker gets to it. The files of the expired slots are deleted once that step is written.
- **Cancel.** `POST /orders/{id}/cancel`, by the order's owner. Cancelling a cancelled order changes nothing
  (`200`). Cancelling an expired one is refused (`409 order_not_active`), even before its end is written.

### 5.3 Serving

A counterparty working on an order it took may need more than its own place has, and places orders of its own
to get it: each names the order it serves in `serves`. The broker keeps the link and checks three things as it
publishes one, in the same step as every other write, so one that races the served order's end loses:

- the served order is active, or the order is refused (`409 order_not_active`, with the served order's `state`);
- its owner said yes to the served order (`409 needs_yes`, with the `answer` it gave, `none` before one);
- it ends no later than the served order (`422 invalid`).

The broker ends nothing for a served order. The counterparty that placed an order ends it, when the order it
serves ends: it hears of that end in the log (`order.ended`) like of any order it took, and cancels what it
placed for it. It does so too as it registers, for the ends it missed while away, so a chain of orders ends link
by link however deep it runs. A counterparty that is down holds up the end of its own orders until it is back.

The links make **threads**: an order that serves none starts one, and every order serving it, or serving one that
does, down the chain, is in it. A thread is read whole: `{"order": …, "summary": …, "serving": [thread, …]}`,
each order with its summary (§4.2) and, under it, the threads of the orders serving it, in publishing order.
`/threads` lists them by the order that starts each, `state` filtering on that order;
`/orders/{id}/thread` answers `{"thread": …, "events_seq": …}`, from the top of the chain the order is in.

---

## 6. Scheduler

The scheduler is a module inside the broker. It shares the broker's database and publishes through
the same path as `POST /orders`, as the schedule's owner, setting `series`.

**Schedule**

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | id | *path* | from `PUT /schedules/{id}`; not sent in the body |
| `owner` | client id | *broker* | owns every order the schedule publishes |
| `template` | object | yes | the `content` of each order it publishes, checked as an order's would be |
| `cron` | string | yes | 5 fields, UTC; returned as sent, compared by meaning |
| `active_for` | duration | yes | at least `PT1M`; each order's `active_until` = run time + `active_for` |
| `state` | `running` · `paused` · `ended` | *broker* | |
| `current_order` | id | *broker* | the latest order it published |
| `next_fire_at` | time | *broker* | the fire time of its next run; `null` while paused or ended |
| `last_error` | string | *broker* | why the latest run failed; `null` once a run succeeds |

`cron` is the classic five fields, minute hour day-of-month month day-of-week, each a `*`, a number, a
range `a-b` or a list of them, with an optional step `/n`; months and days of the week also take their
three-letter English names, and Sunday is 0 or 7. When both day fields are restricted, a day that
matches either one fires, as in Vixie cron. A cron that names no date that exists, such as `0 0 30 2 *`,
is refused.

**Runs**
- At each cron fire time of a running schedule there is one **run**, as one step: if
  `current_order` is still active, it is cancelled; a new order is published with the template as its
  content, `active_until` = run time + `active_for` and `series` = the schedule; and `current_order` points
  to it. In the log, the old order's `order.ended` comes before the new one's `order.published`, and the
  schedule's `schedule.changed` follows them. A schedule never has two orders active at once.
- If the owner already cancelled the last order by hand, the run just publishes.
- A run's **fire time** names it: the order id is the UUID v5 with the schedule's id as namespace and the fire
  time's Unix seconds, in decimal, as name. A run that finds its order already there, in its series and
  published at or after its fire time, has already happened, so a crash in the middle of a run never publishes
  twice; any other order under that id fails the run, as taken. Its **run time** is when it actually happens,
  and `active_until` counts from it.
- **Missed fire times** (the broker was stopped or its host asleep): one run for the latest missed fire time,
  on start or wake, never a burst. Fire times before a schedule was created, changed or resumed are never
  missed: it first runs at the next fire time after.
- A run that fails sets `last_error`, writes `schedule.changed`, and leaves the next fire time to try again.
  It cancels nothing, and `current_order` stays as it was.
- `active_for` may be longer than the time between runs: each order is then cancelled by the next run. It
  may be shorter: each order then expires on its own, and the schedule has no active order until the next
  run.

**Changes**
- `PUT /schedules/{id}` creates a schedule (`201`), or changes its `template`, `cron` and `active_for`
  (`200`), by its owner only (`403 not_owner`). A change applies from the next run, or at once when its
  owner asks for a run.
- **Run now:** `POST /schedules/{id}/run` with `{"order": <id>}`, by its owner, runs a running schedule at
  once: a run like any other, as one step, whose order takes the id the owner chose instead of a fire time's.
  `next_fire_at` doesn't move, unless a fire time is already due: the run takes its place, and the next fire
  time is the first after now. Asked again by its owner with an order of its series under that id, the run
  has already happened: `200`, with the schedule as it is now, whatever changed since. That id outside its
  series, or another client's, is `409 id_conflict`. A paused schedule is refused (`409 schedule_paused`), and
  so is an ended one (`409 schedule_ended`); a run whose order can't be published (`active_until` past the
  year 9999) is refused with `422`, and changes nothing. An owner names its runs its own way: an id that a
  later fire time would name makes that fire time's run fail, as taken.
- **Pause:** no runs; the current order runs out on its own. **Resume:** runs again from the next fire time.
- **Delete:** the schedule ends. It never runs again, its current order runs out on its own, and it is kept,
  so its orders' `series` still resolve. An ended schedule can't be changed, paused or resumed
  (`409 schedule_ended`): a late retry never brings it back.

---

## 7. Events

One global, append-only log, kept forever. Every event has `seq` (an integer increasing across the whole
log, which identifies the event), `type`, `at` (when it was written) and `data`.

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
- A page holds at most `limit` events, and stops early once their `data` passes 4 MiB: the event that takes
  it past is the page's last, so a page always holds at least one event. A page cut short this way has
  `next_after` at its last event.
- `log_id` is made at random when the database is created. A cursor beyond the end of the log, or a
  `log_id` that isn't this database's, gets `409 cursor_unknown` carrying `last_seq` and `log_id`, so a bot
  whose cursor belongs to an older database notices.

| Event | `data` | Typical readers |
|---|---|---|
| `counterparty.registered` | the counterparty; written on registering and on every change | anyone |
| `counterparty.unregistered` | the counterparty | anyone |
| `order.published` | `order`, the order; `audience`, the ids of the counterparties it is offered to | counterparties |
| `offer.answered` | the offer (§4.7) | owners |
| `offer.looked` | the offer, with its `looked_at` and what it `missed` | owners |
| `slots.reserved` | `order_id`, `counterparty`, `reservation`, `numbers` | owners |
| `finding.posted` | `order_id`, `n`, `counterparty`, the envelope, the file list, the order's `owner` and `series` | owners |
| `slot.released` | `order_id`, `n`, `counterparty` | owners |
| `order.ended` | `order_id`, `state` (`expired` · `cancelled`), `ended_at`, the summary | everyone |
| `schedule.changed` | the schedule | anyone |

Uploads write no events. A slot's expiry is part of `order.ended`.

---

## 8. API (HTTP + JSON)

### 8.1 Identity

Every request carries a bearer token. The token gives the caller's client id: every client is a counterparty,
and makes any of the writes below. A missing or unknown token gets `401`. Reads are open to every client; writes
are checked against ownership: an order or schedule changes only for its owner, an offer only for its
counterparty, and a slot only for its holder.

### 8.2 Reads (everyone)

| Method | Path | Does |
|---|---|---|
| `GET` | `/events?after=&types=&log_id=&limit=` | the global log (§7) |
| `GET` | `/orders?state=&owner=&series=&serves=&offset=&limit=` | orders, in publishing order |
| `GET` | `/orders/{id}` | the order, its offers and its summary (§4.2) |
| `GET` | `/threads?state=&offset=&limit=` | the orders that serve none, in publishing order, each with its thread (§5.3) |
| `GET` | `/orders/{id}/thread` | the whole thread the order is in, from the order at its top (§5.3) |
| `GET` | `/orders/{id}/slots?state=&holder=&offset=&limit=` | an order's slots, by number |
| `GET` | `/orders/{id}/slots/{n}` | one slot, with its envelope once ready |
| `GET` | `/orders/{id}/slots/{n}/files/{name}` | a file, once its slot is ready (§4.5) |
| `GET` | `/findings?order=&series=&counterparty=&ref=&offset=&limit=` | findings across orders, in the order they became ready |
| `GET` | `/counterparties?state=&offset=&limit=` | counterparties, in registration order |
| `GET` | `/counterparties/{id}` | one counterparty, with `active_offers` and `events_seq` (§4.6) |
| `GET` | `/schedules?state=&owner=&offset=&limit=` | schedules, in creation order |
| `GET` | `/schedules/{id}` | one schedule |

- **Lists** page by `offset` and `limit` (default and maximum in §9; a larger `limit` gets `422`) and answer
  with `{"items": […], "offset": …, "limit": …, "total": …, "events_seq": …}`. `total` counts the items
  the filter matches at `events_seq`. The event log is not a list: it is a feed read by its `after` cursor
  (§7).
- **One thing** is answered under its own name, with `events_seq`: `{"slot": …, "events_seq": …}`,
  `{"counterparty": …, "active_offers": […], "events_seq": …}`, `{"schedule": …, "events_seq": …}`, and the
  order's shape in §4.2. A file download is its bytes alone.
- Every list has a fixed order by an immutable key, and only ever grows at its end: nothing is deleted.
  Paging a list filtered on fields that never change (an order's owner, series or served order; a finding's order,
  series, counterparty or ref) never skips or repeats an item. A filter on `state` serves views: an item that
  changes state between two pages can shift the pages.
- **Newest first** is paging from the end: with the `total` of a first read, the newest page is at
  `offset` = `total` − `limit`, the one before it `limit` earlier, and so on, each shown in reverse.
  Items that arrive meanwhile land after `total` and shift none of those pages.
- **`events_seq`**, on every JSON read, is the end of the event log at the moment of the read. Whatever
  changed after it is in the log after that `seq`, except a slot's files: uploads and file deletes write no
  events, so read the slot to see its files.
- A **finding** in a list is its slot, with the envelope, the file list and `posted_seq`, so an owner can
  skip files it already has.

### 8.3 Writes

A write answers in the shape of the matching read (§8.2), with `events_seq`: `{"order": …}`, `{"offer": …}`,
`{"slot": …}`, `{"schedule": …}`, `{"counterparty": …, "active_offers": […]}`. A reservation answers
`{"numbers": […]}` and an upload `{"file": …}`.

**Placing orders**

| Method | Path | Body | Does | Success |
|---|---|---|---|---|
| `POST` | `/orders` | order | publish | `201` order |
| `POST` | `/orders/{id}/cancel` | none | cancel one of its own orders | `200` order |
| `PUT` | `/schedules/{id}` | schedule | create a schedule, or change one of its own | `201` created, `200` changed |
| `POST` | `/schedules/{id}/pause` · `/resume` | none | pause or resume | `200` schedule |
| `POST` | `/schedules/{id}/run` | `{"order": <id>}` | run it now (§6) | `200` schedule |
| `DELETE` | `/schedules/{id}` | none | end it | `204` |

**Taking orders**

| Method | Path | Body | Does | Success |
|---|---|---|---|---|
| `PUT` | `/counterparties/me` | counterparty | register or update | `200` counterparty |
| `DELETE` | `/counterparties/me` | none | unregister | `204` |
| `PUT` | `/orders/{id}/answer` | answer | answer the offer, yes or no, once | `200` offer |
| `POST` | `/orders/{id}/looked` | none, or `{"missed": <what>}` | say that it has looked through all it has, or what it keeps missing | `200` offer |
| `POST` | `/orders/{id}/slots` | reservation | reserve slots | `201` `{"numbers": […]}` |
| `PUT` | `/orders/{id}/slots/{n}/files/{name}` | bytes | upload or replace a file, until ready | `200` file |
| `DELETE` | `/orders/{id}/slots/{n}/files/{name}` | none | remove a file, until ready | `204` |
| `POST` | `/orders/{id}/slots/{n}/ready` | envelope | seal the slot: it becomes a finding | `200` slot |
| `POST` | `/orders/{id}/slots/{n}/release` | none | give up a slot that isn't ready | `200` slot |
| `POST` | `/orders/{id}/findings` | `{"id": <reservation>, "fingerprint": …, "observed_at": …}` | post a finding of its own again as it was (§4.5): reserves one slot, fills it and seals it | `201` slot |
| `POST` | `/files/known` | `{"fingerprints": […]}`, 1000 at most | say which files it needn't upload; changes nothing | `200` `{"known": [{"fingerprint", "media_type", "size"}]}` |

### 8.4 Repeats

A request that would change nothing writes no event and answers as a success, with the object as it is now.

| Write | Changes nothing | Refused |
|---|---|---|
| `POST /orders` | same id, identical body: `200` | same id, another body: `409 id_conflict` |
| `POST /orders/{id}/slots` | same reservation id on the same order, identical body: `200`, the same numbers | same id with another body, or on another order: `409 id_conflict` |
| `PUT /schedules/{id}` | identical to the schedule as it is: `200`, even once ended | a change to an ended schedule: `409 schedule_ended` |
| `PUT /orders/{id}/answer` | identical answer: `200` | another answer: `409 answer_final` |
| `POST /orders/{id}/looked` | said before, or `missed` after it has looked through all: `200` | |
| `POST /orders/{id}/cancel` | already cancelled: `200` | expired: `409 order_not_active` |
| `POST …/slots/{n}/ready` | ready with an identical envelope: `200` | another envelope: `409 slot_ready`; released or expired: `409 slot_released` / `slot_expired` |
| `POST /orders/{id}/findings` | | the reservation's slot is closed, by this very call or another: `409 slot_ready` / `slot_released` / `slot_expired` |
| `POST …/slots/{n}/release` | already released: `200` | ready or expired: `409 slot_ready` / `slot_expired` |
| `PUT …/files/{name}` | it replaces the file: `200` | the slot isn't open: `409 slot_ready` / `slot_released` / `slot_expired` |
| `DELETE …/files/{name}` | no such file in an open slot: `204` | the slot isn't open, file or no file: as above |
| `PUT /counterparties/me` | identical body while registered: `200`; while unregistered it registers again | |
| `DELETE /counterparties/me` | already unregistered, or never registered: `204` | |
| pause · resume · `DELETE /schedules/{id}` | already so: `200` · `200` · `204` | pause or resume of an ended schedule: `409 schedule_ended` |
| `POST /schedules/{id}/run` | an order of its series already under that id, by its owner: `200`, the schedule as it is now | that id outside its series or by another client: `409 id_conflict`; a paused or ended schedule: `409 schedule_paused` · `schedule_ended` |

Ids are unique per kind of object across all clients: an order id another owner already used gets
`409 id_conflict`.

### 8.5 Errors

Every error has one body, `{"error": "<code>", "message": "<what was refused and why>"}`. An
`order_not_active` also carries the order's `state`, an `answer_final` the `answer` and `reason` given, a `needs_yes` the `answer` (`none` before one), a `409` about
a slot the slot's `state`, a `not_holder` the slot's `holder`, and a `disk_full` the bytes `free` and the
`floor`.

| Status | Code | When |
|---|---|---|
| `400` | `bad_request` | the body isn't JSON, or a query parameter can't be read or isn't one the route takes; an upload whose `Content-Type` isn't visible ASCII, or whose body stops before its end |
| `401` | `unauthenticated` | no token, or an unknown one |
| `403` | `not_owner` | an owner changing another owner's order or schedule |
| `403` | `not_in_audience` | a counterparty answering, reserving or saying it has looked on an order it has no offer on |
| `403` | `not_holder` | a counterparty writing to a slot another counterparty holds |
| `404` | `not_found` | the path names something unknown, or isn't served with this method; for a file, only on `GET`, where a deleted file is unknown |
| `409` | `id_conflict` | the id is known: with another body, on another order, or for another client |
| `409` | `order_not_active` | an answer, `looked`, reservation or cancel on a closed order; an order serving a closed one |
| `409` | `answer_final` | an answer that differs from the one already given |
| `409` | `needs_yes` | a reservation or a `looked` by a counterparty that hasn't answered yes; an order serving one its owner hasn't answered yes |
| `409` | `slot_ready` · `slot_released` · `slot_expired` | a write to a slot that is no longer open |
| `409` | `slot_not_ready` | a file of a slot that isn't ready yet |
| `409` | `schedule_ended` | a change to an ended schedule, or a run of one |
| `409` | `schedule_paused` | a run of a paused schedule |
| `409` | `cursor_unknown` | an event cursor beyond the end of the log, or another database's `log_id` |
| `413` | `too_large` | a JSON body over its limit (§9) |
| `422` | `invalid` | a body that breaks a rule: unknown field, `active_until` in the past, a no without a reason, a bad file name, a ready with no files or with a role naming a missing file, a cron or duration that can't be read; a run whose order can't be published; an order serving an unknown order, or ending after the one it serves |
| `422` | `invalid` | a query parameter out of range, such as `limit` over its maximum |
| `507` | `disk_full` | an upload that starts below the free-disk floor, or would go below it |

**Order of checks:** `401`, then `400` and `413`, then `422` for a body that can't be
read as what it should be: an unknown or missing field, or a value of the wrong type or form. Such a body is
never a repeat. Then, for `POST /orders` or a reservation whose id is already known, the answer at once: `200`
or `409 id_conflict`, checking nothing else; a run whose order id is already known answers so once its
schedule is found. Then `404`, `403`, a repeat that changes nothing (`200`), `409`, `422`, `507`. When several
`409`s apply, a closed order comes first: `order_not_active` before `answer_final` or `needs_yes`. A write to
a slot answers with the slot's state, and an open slot of a closed order is expired. Uploads add the check
made when the body is complete (§4.4).

---

## 9. Implementation

- Rust, one binary (`broker`), one PostgreSQL database, migrated at start. Tables: `event_log`, `counterparties`,
  `orders`, `offers`, `reservations`, `slots`, `slot_files`, `blobs`, `events`, `schedules`. A finding is a ready
  slot: `slots` keeps the envelope in columns, indexed for the finding filters, with the `seq` of its
  `finding.posted`. Each order holds its next slot number, and its `content` as the JSON text it arrived
  as (`json`, which keeps the text, not `jsonb`). A repeat is compared with what is stored (§4.1).
- Bytes are kept once. A file in `slot_files` points at its blob, and `blobs` holds each blob's SHA-256 and size:
  bytes sent again are matched by that hash, and the copy just sent is dropped. A blob its last file let go of loses its
  row, then its bytes, within a second or so.
- Blobs sit behind a file store keyed by their plain ids. Names and hashes live only in the database
  and never reach the store, so a disk's own rules about case don't matter. The
  store in use keeps files on local disk, in `blobs/<id>` under the folder it is given:
  an upload is streamed to a temporary file, fsynced, and renamed into place before its row is written,
  and the free-disk floor is its own check. Another store, such as S3, can replace it without touching
  the rest of the broker.
- Each state change and its events are written in one transaction (an outbox), so a client never sees an
  event for a change that didn't happen, or the reverse.
- **One write at a time.** `event_log` holds one row: the log's `log_id` and its `last_seq`. Every write
  transaction locks that row first, then reads what it needs, decides and writes, so writes apply one at a
  time. Its events take the next `seq`s, with no gaps, and commit in `seq` order: a reader that has seen
  `seq` n never later finds an event below n committing behind it. Reads use a snapshot and never wait.
- **The clock.** Every write reads the wall clock once, and first ends every order whose `active_until` has
  passed, earliest first, before applying its request; the request then reads what those endings wrote.
  A tick about every second looks for due orders and, only when it finds some, writes their ends with no
  request; it also runs the schedules that are due. The broker's time never runs back: it is the later of
  the wall clock and the latest time it has used, starting from the newest event's `at`, so a clock stepped
  back can't reopen what was already judged closed. Nothing waits on a long timer: the host may sleep (a
  laptop does), and a monotonic clock stops while it does. On wake the next tick catches up.
- A file replaced, removed, or left in a slot that closes without becoming ready is discarded by the
  transaction that changes the slot: it leaves the slot's list at once, and the tick deletes its bytes
  after that commits, then its row. On start, before serving, the broker deletes every stored file no row
  records: one a crash cut off between storing and recording it.
- A commit is durable before it is answered (Postgres's `synchronous_commit`, on by default). On a Mac,
  Docker's VM sits between Postgres and the disk; what a power loss does there is the host's risk. There
  are no backups.
- Clients and their tokens come from `clients.toml`, mounted into the broker's container (client id and
  token), read at start. No sign-up flow. Tokens are compared in constant time and never logged.
- Each request logs one line when its answer starts: route, client, status and time taken. A file
  download logs one more when its body ends, with the bytes sent out of the file's size, so a download cut
  short shows.
- It runs in containers started by `infra/compose.yaml`, anywhere Docker runs: the broker and its
  Postgres. The broker's port is published on the host's 127.0.0.1 only; bots and the UI reach it on
  compose's own network. Postgres sits on a network only the broker joins. The database and the files
  live in volumes.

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
| an event page | `limit` events, ending with the one whose `data` takes the page past 4 MiB |
| the event log's long poll | 30 s |
| the free-disk floor | 2 GiB, configurable |

---

## 10. Decisions

- Counterparties are black boxes. Silence is an unanswered offer; load is their problem.
- Owners judge, and recognising "already seen" is their problem. Nothing flows from an owner to the
  counterparties that take its order except the order, and findings carry no score.
- There are no roles: every client is a counterparty that may place orders and take them. Registering is what
  makes a counterparty take orders, and none is offered its own.
- An order's content is one opaque object; the broker never interprets it.
- Orders are one-shot and immutable, active for a period set by the owner. A counterparty answers each offer once,
  yes or no, while it is active.
- A counterparty says once that it has looked through what it has, and says so when it can't. Without it an owner could only
  guess from silence that a search is complete, or that it never will be.
- Recurring requests live in the scheduler: each run cancels the last order and publishes the next. There is
  no long-running watch order and no amendment.
- No cost controls: the broker neither limits nor records what counterparties spend.
- All counterparties are our own bots.
- Everything is global and transparent: everyone reads everything. Only writes are tied to identity.
- Results are stored in the broker. A finding is a slot of files **as found**, any media type, filled while
  the order is active and sealed when ready. A structured description is one more file.
- Findings, their files and events are kept forever, and nothing is retracted. Files have no size
  limit.
- The broker is written in Rust; this spec stays language-neutral.

