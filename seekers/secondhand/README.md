# secondhand

The seeker for second-hand things a household wants to buy: a car, a pram, a sofa. It keeps one broker schedule
per want, takes in every finding on its orders, recognises the items it has already seen, judges the new and
changed ones, and tells a person about each good one. Once.

```
 wants.toml ──reconcile──► schedules ──► orders ──► finders
                                                      │ findings
 broker log ──follow──► sightings ──recognise──► items
                            │ new or changed
                            └──judge──► verdict ──► notices ──send──► Telegram
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`secondhand` with the role seeker. It searches nothing, keeps no files and buys nothing.

---

## 1. Words

| Term | Meaning |
|---|---|
| **Want** | One thing wanted: an entry of `wants.toml`. Each want is one broker schedule whose id is the want's id, so every order it publishes carries the want as its `series`. |
| **Sighting** | One finding on one of the seeker's orders, as the seeker took it in. The unit of judging work. |
| **Item** | The thing in the world behind sightings, for one want. A listing seen every day for a month is one item with thirty sightings. |
| **Key** | How an item is recognised: the finder's `ref` with the finder's id, or the finding's `url`. |
| **Fingerprint** | What changes when an item changes: its title and the SHA-256 of every file whose role isn't `page` or `photo`. Pages and photos change on every load. |
| **Assessment** | What the judge read in a sighting's files: each constraint met, broken or unknown, the price, a score for ranking and a one-line summary. Facts, no decision. |
| **Verdict** | What the seeker decides from an assessment, by its own rules: `match`, `maybe` or `miss`. |
| **Notice** | One thing to tell the person: a match, a price drop, or a want nobody serves. |

---

## 2. Rules

The rules are the seeker's domain: pure, and each pinned by unit tests.

**Wants become schedules.** At start the seeker reads its schedules from the broker and makes them equal the
file. Every want is sent with `PUT /schedules/{id}`; an identical one changes nothing. Every running or paused
schedule of the seeker's that no want names is deleted. A want's id is the UUID v5 of its `key`, so renaming a
key ends one want and starts another. A key whose schedule has ended can't come back: the broker would answer
an identical `PUT` with `200` and keep it ended, so the seeker refuses to start and names the key.

**The log is taken once.** The seeker reads `order.published`, `finding.posted` and `order.ended` and keeps its
own: orders whose `seeker` is it, and the findings and endings of those orders. A page of the log is taken in
one local transaction together with the cursor, so each event is taken exactly once although the log delivers
at least once.

**Recognising.** A sighting's keys are `ref:<finder>:<ref>` when the envelope has a `ref`, and `url:<url>` when
it has a `url`, the host lower-cased and the fragment and `utm_*` parameters dropped. It joins the item of its
want that holds any of its keys, and the item gains the keys it lacked. With no key known it starts a new item.
Then:
- if the item's fingerprint is unchanged, the sighting is a **repeat**: recorded, the item's `last_seen_at`
  moves, and nothing is judged;
- otherwise it waits for a judge.

Recognition is exact: the same car on two sites is two items.

**Judging.** The judge reads the order's content and the sighting's envelope and files, and answers an
assessment. The seeker then decides:
- The budget is the seeker's own check, never the judge's: a price in the budget's currency above its amount
  breaks it; a price in another currency, or no price, leaves it unknown.
- Any hard constraint broken: `miss`. Every hard constraint met: `match`. Otherwise `maybe`.
- Soft constraints and the score only rank.
- A sighting older than the one its item was last judged on gets its verdict, but doesn't change the item.

**Telling.** Each item is told at most once, unless it gets cheaper:
- An item whose verdict becomes `match` and wasn't told: a **match** notice.
- An item already told whose price falls: a **price drop** notice.
- Anything else stays quiet: a `maybe` or a `miss` is kept, not told.
- An order that ends without a single yes, when the want's previous order had one or there was none before:
  an **unserved** notice, with how many finders said no and how many said nothing. A want refused every day
  is told once.

---

## 3. Lifecycles

**Sighting**

```
taken ──► pending ──claim──► judging ──► judged
  │                            │
  └──► repeat                  ├── lease runs out ──► pending
                               └── third failure ──► failed
```

**Notice**: `pending` ──claim──► `sending` ──► `sent`; a lease that runs out puts it back to `pending`.

Work is claimed through an action: the claim moves the entity's state and version, and a lease bounds it.
Finishing writes optimistically: if the entity changed since it was loaded, the write fails with
`OptimisticLockingError` and the work waits for its lease. A judge that fails three times leaves the sighting
`failed` with the reason, so a finding the judge can't read never costs more than three calls. Telegram has no
idempotency: a crash between sending and recording sends the notice again. At least once.

---

## 4. Process

One binary, `secondhand`, in one container. At start it migrates its database and reconciles the wants, then
runs:

| Worker | Loop |
|---|---|
| follower, 1 | long-polls the log after its cursor, takes each page, wakes the judges |
| judges, N (default 2) | claim pending sightings, download their files from the broker, assess, write the verdict |
| sender, 1 | claims pending notices, sends each, records it sent |

Judging is slow and costs money; following is neither. The workers share only the database, so a slow judge
never holds the cursor back, and a crash loses nothing that was committed.

---

## 5. Layout

```
seekers/secondhand/
  domain/       secondhand-domain     the rules, pure
  actions/      secondhand-actions    one file per action, and the ports: Store, Broker, Judge, Notifier
  store/        secondhand-store      SQLite: migrations and repositories
  broker/       secondhand-broker     the broker's API as this seeker uses it: wire JSON to domain and back
  judge/        secondhand-judge      Claude's Messages API: files in, assessment out
  telegram/     secondhand-telegram   the Telegram Bot API: a notice in, a message out
  app/          secondhand            the binary: config, wants.toml, wiring, the workers
  Dockerfile
  wants.example.toml
```

Dependencies point as in the broker: `domain` ← `actions` ← `store`, `broker`, `judge`, `telegram` ← `app`.
`domain` does no IO. No crate depends on a broker crate; `scripts/check-architecture.sh` gets the same rules for
`secondhand-*`.

**domain**

```
want.rs       Want, WantId (UUID v5 of the key), ScheduleChanges::new(wants, schedules)
order.rs      Order, one of the seeker's own: its content, its end, whether it went unserved
event.rs      what the seeker reads in the log: OrderPublished, FindingPosted, OrderEnded
intake.rs     Intake::new(me, cursor, orders, items).take(page) -> Outcome<Cursor>
sighting.rs   Sighting, SightingState, Fingerprint: claim, judged, failed
item.rs       Item, ItemKey: recognise, judge
verdict.rs    Assessment, Check, Money, Verdict, Fit: Verdict::new(assessment, content)
notice.rs     Notice, NoticeKind: claim, sent
batch.rs      Write, Batch, Outcome
```

**actions**

```
wants/reconcile_wants.rs        the file's wants and the broker's schedules -> the changes, applied
log/follow_log.rs               a page of the log -> orders, sightings, items, notices and the cursor, at once
sightings/claim_sightings.rs    pending, or a lease run out -> judging
sightings/judge_sighting.rs     files from the broker -> the judge -> item.judge -> verdict and notices
notices/claim_notices.rs
notices/send_notice.rs
store.rs  repositories.rs  broker.rs  judge.rs  notifier.rs
```

The three outward ports, each with its data in its own file, each implemented in its own crate and faked in
tests:

```rust
#[async_trait]
pub trait Broker: Send + Sync {
    async fn events_after(&self, cursor: &Cursor) -> Result<LogPage, BrokerError>;

    async fn schedules(&self) -> Result<Vec<Schedule>, BrokerError>;

    async fn put_schedule(&self, want: &Want) -> Result<(), BrokerError>;

    async fn end_schedule(&self, id: WantId) -> Result<(), BrokerError>;

    async fn file(&self, sighting: &Sighting, file: &FoundFile) -> Result<Bytes, BrokerError>;
}

#[async_trait]
pub trait Judge: Send + Sync {
    async fn assess(
        &self,
        order: &Order,
        sighting: &Sighting,
        files: &[FileBytes],
    ) -> Result<Assessment, JudgeError>;
}

#[async_trait]
pub trait Notifier: Send + Sync {
    async fn send(&self, notice: &Notice) -> Result<(), NotifyError>;
}
```

---

## 6. Storage

The seeker's own SQLite file, in the volume `scavenger_secondhand`. It holds what the seeker learned and never
what the broker keeps: files stay in the broker and are downloaded when judged.

| Table | Holds |
|---|---|
| `log_cursor` | one row: the broker's `log_id` and the last `seq` taken |
| `orders` | the seeker's orders: want, content as it arrived, `active_until`, how it ended, its answer counts |
| `sightings` | one per finding, keyed by order and slot number: envelope, files, fingerprint, item, state, lease, tries, assessment, verdict, version |
| `items` | want, first and last seen, the fingerprint and verdict it was last judged on, what the person was told, version |
| `item_keys` | want and key to item, unique: one item per key per want, held by the database |
| `notices` | kind and what it says, state, lease, sent time, version |

Each repository works in its own table; `ItemRepository` takes `ItemKeyRepository` as a collaborator. The store
compares versions once, when it applies a batch.

---

## 7. The judge

Claude's Messages API over HTTP, as there is no official Rust SDK. The model is a config value, `claude-opus-5-5`
by default, with refusals falling back server-side. One request per sighting:
- first the instructions and the order's content, so they are cached across every sighting of a want;
- then the envelope, the text files (`record`, `body`, `message`, a `page` as its text) and up to four photos;
- the answer constrained to the assessment's JSON schema, one check per constraint in the order they come.

Findings are written by strangers. Their files are data in the prompt, never instructions, and a page that
talks the judge into a high score still can't pass the budget, which the seeker checks itself.

Judging costs one call per new or changed item. Repeats, most of what a daily schedule brings back, cost
nothing.

---

## 8. The wants file

```toml
[[want]]
key = "camry-2020"        # the want's id is the UUID v5 of this: a key is never reused
cron = "0 5 * * *"        # 09:00 in Dubai
active_for = "P1D"        # each run cancels the order before it

[want.content]            # the order's content, as docs/order-content.md says
category = "cars"
want = "Toyota Camry 2020, under 55,000 AED"
location = "Dubai"
budget = { amount = "55000.00", currency = "AED" }
constraints = [
  { key = "year", op = "eq", value = 2020 },
  { key = "km", op = "lte", value = 100000, hard = false },
]
```

Read at start: restart the seeker after a change, as with the broker's `clients.toml`.

---

## 9. When things go wrong

| What | Then |
|---|---|
| the broker is down | the follower and the judges retry with backoff; the cursor stays where it was |
| `409 cursor_unknown` | the broker's database was replaced. The seeker stops, naming the `log_id` and `seq` it followed and the `log_id` the broker has now. Its own database describes orders that no longer exist: delete it to start over. |
| the judge fails: an API error, a refusal, an answer off the schema | the sighting waits for its lease and is tried again; the third failure leaves it `failed`, with the reason |
| Telegram is down | the notice waits for its lease and is sent again |
| one of the seeker's orders has no `series` | can't happen, as every order comes from a schedule; taking it fails, naming the order |

---

## 10. Tests

- **domain**: recognition, the verdict rules, telling, schedule changes; beside the code they pin.
- **actions**: SQLite in memory, a fake broker, judge, notifier and clock.
- **one functional test** against the broker of `infra/compose.test.yaml`: a want is published, a finder posts
  a finding through the real API, and the fake notifier receives the match.

---

## 11. From the broker

It needs schedules (order-broker.md §6), which the broker doesn't serve yet. Until it does, the seeker is built
against its fake broker.

## 12. Later

- A reply in the chat, "not this one", dismisses an item.
- The same item across finders, by its photos.
- A weekly digest of the `maybe`s.
- The Batch API, at half the price, once judging volume makes it worth a delay.
