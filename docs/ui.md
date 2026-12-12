# Scavenger UI

A seeker console for the order broker. It shows what the broker holds, findings first, and publishes orders
and schedules of its own. It is a client like any bot: it reaches the broker only through the API of
[the broker's spec](order-broker.md) §8 and imports none of its code.

---

## 1. Who it is

- **One seeker client,** `ui-seeker` by default, listed in the broker's clients file like every other
  client. Every read is open to every client (§8.1), so it sees every order, finding, schedule and finder
  and the whole log. It writes only as that seeker: it publishes and cancels its own orders and creates,
  changes, pauses, resumes and ends its own schedules. A seeker's writes on someone else's order or schedule
  are refused by the broker, and the UI shows the refusal.
- **The token stays on the server.** The UI reads it from the clients file at start. Browsers talk to the
  UI alone: they never see a token and never reach the broker.
- **No store of its own.** The broker is the truth. Every page is a fresh read, labelled with the
  `events_seq` it reflects, so two pages can be told apart in time.

## 2. Pages

In the order of importance the owner gave them.

| Route | Shows | Writes |
|---|---|---|
| `/` | findings, newest first, filtered by `order`, `series`, `finder` and `ref`; each with its envelope, its finder, its order and its photos | |
| `/orders` | orders, newest first, filtered by `state`, `seeker` and `series` | |
| `/orders/{id}` | the order: content, times, state, summary, each offer with its answer and reason, its slots and findings | cancel, when it is the UI's own and active |
| `/orders/new` | the publish form: content and `active_until` | publish |
| `/schedules` | schedules, filtered by `state` and `seeker` | |
| `/schedules/{id}` | the schedule: template, cron, `active_for`, state, `next_fire_at`, current order, `last_error`, and its orders, newest first | pause, resume, end, when it is the UI's own |
| `/schedules/new` · `/schedules/{id}/edit` | the schedule form: template, cron, `active_for` | create, change |
| `/log` | the latest events, newest at the bottom, filtered by type; each links to what it changed | |

Every page carries the same header: the pages, the client it acts as, the broker it reached and the
`events_seq` of its read. Filters and pages live in the URL, so any view can be linked and reloaded.

Lists show newest first by paging from the end (§8.2): the first read's `total` fixes where the list
ended, and every older page is counted back from there, so arrivals never shift them. The page links carry
that end, so a linked page shows the same items later.

## 3. Content and files

- **Content is shown as it came:** an order's content and a schedule's template are pretty-printed JSON,
  never read for meaning (§3.7). The forms take JSON and send it as typed.
- **Files are streamed through the UI** from the broker's file read, under `/files/{order}/{n}/{name}`,
  with the media type the broker gives. Images show inline; other files are links.

## 4. Writes

- Writes are HTML forms posted to the UI, which makes the broker request as `ui-seeker` and then redirects
  to what changed.
- **A repeat changes nothing.** The publish form carries the new order's id, made when the form is drawn,
  and the schedule form its schedule's id, so a form sent twice repeats the write instead of doubling it
  (§8.4).
- **A refusal is shown as it came:** the broker's error code and message, beside the form, with what was
  typed kept. The UI never rewords a broker message.
- Ending a schedule asks once: an ended schedule never runs again.

## 5. Live

- **One follower** reads the broker's log for the whole UI, by long poll from the last `seq` it saw, and
  fans each event out to the open pages as server-sent events. However many browsers are open, the broker
  sees one reader.
- The findings page adds a `finding.posted` that matches its filters as a card at the top; the log page
  appends every event that matches its types.
- **A broken stretch is said, not hidden.** If the follower can't read for a while, or the log's `log_id`
  changes, it starts again from the log's end and the open pages say they missed a stretch, with a reload
  link.

## 6. When the broker can't answer

- **Unreachable:** the page says the broker at its URL can't be reached, and why, and the UI keeps
  serving. It recovers by itself once the broker answers.
- **The token is refused:** the page says the broker refuses `ui-seeker`'s token.

## 7. Running it

- The crate is `ui/`, package `ui`: the app in `lib.rs`, `main.rs` only starts it.
- It starts from `infra/compose.yaml` as the service `ui`, after the broker is healthy, published on the
  host's `127.0.0.1:7701` only, with the clients file mounted read-only.
- Its configuration: the broker's URL, the clients file and its client id.
