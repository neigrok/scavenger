# Scavenger UI

A console for the order broker. It shows what the broker holds, findings first, and publishes orders and
schedules of its own. It is a counterparty like any bot, one that places orders and never takes them: it reaches the broker only through the API of
[the broker's spec](order-broker.md) (cited here as "broker §n") and imports none of its code.

---

## 1. Who it is

- **One counterparty,** `ui` by default, listed in the broker's clients file like every other
  client. It never registers, so it is offered no orders. Every read is open to every client (broker §8.1), so it sees every order, finding, schedule and
  counterparty and the whole log. It writes only as that counterparty: it publishes and cancels its own orders and
  creates, changes, pauses, resumes and ends its own schedules. A write on someone else's order or schedule
  is refused by the broker, and the UI shows the refusal.
- **The token stays on the server.** The UI reads its own entry from the clients file at start. Browsers
  talk to the UI alone: they never see a token and never reach the broker. The clients file is mounted
  read-only; the UI reads no other entry.
- **No store of its own.** The broker is the truth. Every page is a fresh read, labelled with the
  `events_seq` it reflects. A page built from several reads is labelled with the lowest of them, the moment
  all of it is at least as new as.

## 2. Pages

In the order of importance the owner gave them.

| Route | Shows | Writes |
|---|---|---|
| `/` | findings, newest first, filtered by `order`, `series`, `counterparty` and `ref` | |
| `/orders` | orders, newest first, filtered by `state`, `owner` and `series` | |
| `/orders/{id}` | the order: its content, times, state, summary, each offer with its answer, its reason, when its counterparty had looked and what it missed, its slots and its findings | cancel, when it is the UI's own and active |
| `/orders/new` | the publish form: content, started from the kind picked (`?answer=report`), and `active_until` | publish |
| `/schedules` | schedules, newest first, filtered by `state` and `owner` | |
| `/schedules/{id}` | the schedule: template, cron, `active_for`, state, `next_fire_at`, its latest order with that order's state, `last_error`, and its orders, newest first | change, pause or resume, end, when it is the UI's own and not ended |
| `/schedules/new` · `/schedules/{id}/edit` | the schedule form: template, a new one started from the kind picked as an order's, cron, `active_for` | create, change |
| `/schedules/{id}/end` | asks once before ending the schedule | end |
| `/log` | the log's latest events, oldest at the top; each links to what it changed | |

- Every page carries the same header: the pages, the client it acts as, the broker it reached and the
  `events_seq` of its read. Filters and pages live in the URL, so any view can be linked and reloaded.
- A filter the UI can tell is wrong, such as an order or series that isn't a UUID, is refused before the
  broker is asked: the form comes back as typed, with a message naming the field. An address the UI can't
  read at all gets a page saying so.
- **A finding** shows its envelope (title, `observed_at`, `ref`, `url`), its counterparty, its order (linked) and
  its files: a file whose media type is `image/*` shows inline, any other is a link. Its counterparty and `ref`
  link to the findings filtered by them. Its `url` is a link only when it is `http` or `https`; any other is
  shown as text, since a counterparty wrote it. A slot that isn't ready shows its file names without links: an open
  slot's files can't be read yet, and a closed one's are gone (broker §4.5).
- **Event links:** an order's events link to the order, a slot's to its order, a schedule's to the
  schedule, and a counterparty's to the findings filtered by that counterparty.

**Newest first.** Lists page from the end (broker §8.2). Every list page first reads the count, then the
page itself. The newest page ends at the count. An older page ends where the page after it began, and its
link carries that end as `upto`, so arrivals never move an item to another page and a linked page lists the
same items later. The page is labelled with the count's `events_seq`. What a list holds is fixed this way,
not how each item stands: every item shows its state as it is now, and a `state` filter can still shift
pages when items change state.

**The log page** pages the same way, counting by `seq`: the log's events take every `seq` from 1 with no
gaps, so its end is its count (broker §7). It reads a stretch of 100 forward from its start, page by page
as the broker cuts them, without a type filter, and filters by type itself: a type filter on a feed read
forward would wait up to 30 s when nothing after the cursor matches.

## 3. Content and files

- **Content is shown verbatim:** an order's content and a schedule's template appear exactly as the broker
  returns them, which is exactly as they were sent (broker §3.7). The UI doesn't re-print, reorder or
  interpret them.
- **Forms send content as typed.** The UI checks that the typed text is a JSON object and places that text
  into the request body unchanged.
- **A new form starts from a kind:** things on offer, a market, a report or research, each with its fields empty and
  its `answer` written in, items too ([order-content.md](order-content.md)). An order that leaves `answer` out is
  taken for items whatever its want asks, so "review" in a want reaches no counterparty that writes reports.
- **Files are streamed through the UI** from the broker's file read, under `/files/{order}/{n}/{name}`,
  where `{name}` takes the rest of the path, each segment percent-encoded. The UI sends the broker's
  `Content-Type` and length, and sets `Content-Security-Policy: sandbox`, `X-Content-Type-Options: nosniff`
  and `Content-Disposition: attachment` itself: the files are served from the UI's own origin, so keeping a
  counterparty's page from running as the UI is the UI's job, whatever the broker sends. An `<img>` ignores
  `attachment`, so images still show inline. A ready slot's files never change, so browsers keep them.
- **Only files go through.** The order must be a UUID, the slot a number and the name a file name by the
  broker's rules (broker §4.4: no empty, `.` or `..` segment), or the UI answers `404` itself and never
  asks the broker: a name that climbs out of the slot would otherwise reach any read the broker has.

## 4. Writes

- Writes are HTML forms posted to the UI, which makes the broker request as `ui` and then redirects
  to what changed. The UI knows the origins it is served at (`UI_ORIGINS`). It answers no request whose
  `Host` isn't one of them, `421`, so a page whose name was rebound to this machine reads and writes nothing,
  and it accepts a form only when its `Origin` is one of them, `403`.
- **A repeat changes nothing.** The publish form carries the new order's id, made when the form is drawn,
  so a form sent twice repeats the publish instead of doubling it (broker §8.4). After a failure the form
  keeps its id, since the write may have landed, including when the broker can't be reached. A
  `409 id_conflict` means the id is taken: the UI reads that order, and if it is the UI's, with the same
  content by meaning, the form was already sent, and the UI shows that order. Its end is not compared: a
  quick duration counts from each send, so a resend ends later. Otherwise the id is another order's, and
  the form draws a new one.
- **A new schedule is made once.** The new-schedule form carries the id drawn with it and sends
  `PUT /schedules/{id}`, so a form sent twice lands on the same schedule: unchanged, it changes nothing
  (broker §8.4); edited, it changes the schedule that form made. A `403 not_owner` means another owner
  holds the id: the form shows that refusal and draws a new id. A change first reads the schedule, so it
  never makes one, and it is refused in the UI's words when the schedule is another owner's or has
  ended. The UI checks only that the template is a JSON object; cron and `active_for` are the broker's to
  read, and its refusal comes back beside the form.
- **Refusals.** The broker's are shown as they came, its error code and message beside the form, with what
  was typed kept; the UI never rewords them. A refusal of what was typed keeps the broker's status (`409`,
  `413`, `422`); any other is a `502`, as in §6. The UI refuses what it can tell is wrong before asking the
  broker, such as content that isn't a JSON object, and says so in its own words, naming the field.
- **Times are UTC,** shown and entered, and labelled so. `active_until` also takes a few quick durations
  from now. A form takes up to 4 MiB, room for the broker's 1 MiB of content however it is encoded.
- Ending a schedule asks once: an ended schedule never runs again.

## 5. Live

- **One follower** reads the broker's log for the whole UI by long poll, sending `log_id` with every read
  and asking for as many events as it keeps. It learns where to start, the log's end and its `log_id`
  together, from the `409 cursor_unknown` a read past the end gets. However many browsers are open, the
  broker sees one reader.
- After a broker outage it resumes from its cursor: the log loses nothing meanwhile (broker §3.4). Only a
  `409 cursor_unknown` breaks the sequence, whether the log isn't the one it was reading or it ends before
  the cursor, as a database restored from a backup does: it starts again from that answer's `last_seq` and
  `log_id`, and every open page says it missed a stretch, with a reload link.
- An event the UI can't read, such as a `finding.posted` whose data doesn't parse or a type the UI doesn't
  know, is kept as unreadable and followed past, with a warning in the UI's log; it never stops the
  follower. The log page shows it with the reason.
- **The page's stream.** A live page opens a server-sent stream, `/live/findings` or `/live/log` with its
  filters, `since`, the seq it was drawn at, and `log`, the `log_id` that seq belongs to: the follower's for
  the findings page, the log's own read for the log page.
  Each message carries a rendered item of the page, with the log seq it came from as its id. A stretch of
  the log with nothing for the page ends in a `seen` message that carries only an id, so a reconnect resumes
  from the last seq looked at, not the last one shown. The follower keeps the last 1000 log events, so a
  page that opens, or reconnects with its last id, gets everything after its seq; if its seq is older than
  that, or its `log` isn't the one the follower is on, it says it missed a stretch. A UI that restarts
  follows from the log's end again, so a page whose seq is older than that end hears it missed a stretch,
  and one that is current goes on. A page drawn before the follower has learned the log isn't live.
- Stopping the UI ends every stream, so it stops at once instead of waiting on open pages.
- Two pages are live: the findings page, on its newest page, adds a `finding.posted` that matches its
  filters as a card at the top; the log page, on its latest stretch, appends every event of its type at the
  bottom. Other pages are reads, reloaded to see more.

## 6. When the broker can't answer

- **Unreachable:** the page says the broker at its URL can't be reached, and why, and the UI keeps
  serving. It recovers by itself once the broker answers.
- **The token is refused:** the page says the broker refuses `ui`'s token.
- **Not found:** a read the broker answers with `404` is the UI's `404`, with the broker's code and message.
  Any other failure is a `502`: the UI built the request, so the browser isn't to blame.
- A page whose read failed shows the failure instead of the header's read label: there is no read to label.

## 7. Running it

- The crate is `ui/`, package `ui`: the app in `lib.rs`, `main.rs` only starts it.
- It starts from `infra/compose.yaml` as the service `ui`, after the broker is healthy, published on the
  host's `127.0.0.1:7701` only, with the clients file mounted read-only.
- Its configuration: the broker's URL, the clients file, its client id, and the origins it is served at,
  `http://127.0.0.1:7701` and `http://localhost:7701` unless `UI_ORIGINS` names others.
