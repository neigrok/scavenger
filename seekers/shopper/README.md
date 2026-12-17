# Shopper

A seeker for a few people, over Telegram. Each of them tells it in a private chat what they want. It asks
what's missing, has the broker look, and sends back each thing the finders found that fits: once, as soon as
it has judged it. It learns from what they say about what it sends, and changes both what it asks for and how
it judges.

```
 person ◄── Telegram bot ──► agent (Sonnet, tools) ──► requests ──sent──► broker schedules ──► finders
                                                                                                  │
 person ◄── cards ◄── judge (Sonnet, text only) ◄── items, each once ◄── finding.posted ◄─────────┘
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`shopper`, with the role seeker.

**Not built yet:** the market (§5, with the judge's and the agent's parts in it), the agent's tools from
`list_items` down, and notices (§8). Until there is a market, the judge and the agent call no price good or bad:
they say only how it stands to what the person would pay.

---

## 1. Scope

**Serves:** a few people, listed in `shopper.toml` by name and Telegram id, each in a private chat with the
bot. Anyone else who writes gets one line naming their id, so whoever runs it can add them, and nothing
more. A group the bot is added to is left.

**Wants:** whatever some finder covers. The agent reads the finders' titles and descriptions before
promising anything, and says so when no finder covers a want instead of starting a request for it.

**Findings:** only those on its own orders. The broker leaves judging, and recognising what was already seen,
to seekers (broker §1): both live here.

## 2. Words

- **Person**: someone on the list, and their chat with the bot.
- **Request**: what one person wants, as it stands now: its terms, its notes and its state, **searching**,
  **paused** or **ended**. The shopper keeps it; the broker runs it as a schedule under the same id.
- **Terms**: what finders look for, as an order's content
  ([order-content.md](../../docs/order-content.md)), never with `answer`: the schedule's template.
- **Notes**: what the person wants that only the judge reads: taste, dislikes, lessons from what they were
  shown. Terms say what to look for; notes say how to pick among what was found.
- **Segment**: what a market is asked for, as an order's content: what, where, which years, never a price. A
  request names the segment its thing belongs to.
- **Market**: what the things in a segment are offered for, as one finder tells it: a line per listing, cheapest
  first ([market-orders.md](../../docs/market-orders.md)).
- **Revision**: counts the changes to a request's terms, segment and notes. A judgment made at an older revision is
  **stale**.
- **Run**: the shopper asking the broker to run a request's schedule at once (broker §6), so a change is
  looked for now rather than at the next fire time. A request counts its runs; the order of its n-th run is
  the UUID v5 of the request's id and `run/n`.
- **Item**: one thing on offer as one finder knows it, by that finder and its `ref`: an ad, a listing, or a
  post, which may offer several things. Its id is the UUID v5 of the two, or of its order and slot without a
  `ref`. The same thing from two finders, or posted in two chats, is two
  items, until the judge finds that one repeats the other.
- **Sighting**: one finding, as one item seen once, at the time the broker's log took it.
- **Judgment**: whether an item suits a request, one for each item found for it, holding the item's newest
  sighting. The judge's **verdict** on it **fits**, **misses**, or **repeats** another item that fits, with a
  reason in one line, and is made at a revision; the person's own **mark**, ✅ or ❌, stands over it.
- **Card**: one item shown for one request in its person's chat: its first photo, its title, why it fits, and
  its buttons, Open, ✅ and ❌. It is named by its message's number in the chat.
- **Agent**: the one who talks: Sonnet, with tools.
- **Judge**: the one who reads an item against a request: Sonnet, one structured answer, text only.
- **Notice**: something the shopper has to tell a person unasked, which starts an agent turn.

## 3. A request runs as a schedule

The shopper stores every change to a request first, then **sends** it: a request whose latest change the
broker hasn't taken is sent, in one loop, again until it is. Every call below is a repeat that changes nothing
when made twice, so a send cut off halfway is made again, whole, and a crash loses nothing. The loop is
told after each turn of the agent, so what one turn changes goes out at once, usually as one change, and it
looks again every minute for what the broker didn't take. A paused or ended request's latest order runs out on
its own (broker §6), so findings may still come on it: a paused one's wait until it is resumed (§6, §7), and an
ended one's are passed over.

| The request is | Sent as |
|---|---|
| searching | `PUT /schedules/{id}` with its terms, `POST …/resume`, then `POST …/run` with its latest run's order |
| paused | `PUT /schedules/{id}` with its terms, then `POST …/pause` |
| ended | `DELETE /schedules/{id}` |

The cadence is the shopper's, `cron` and `active_for` from `shopper.toml`: by default it runs once a day and
each order is active for two days, so one is always active and a finder that searches only while an order is
fresh, like Dubizzle, keeps searching. A cadence changed there reaches a request the next time it is sent,
with new terms or another state; the agent tells people that searches repeat every day.

| The agent | Revision | Run |
|---|---|---|
| starts a request | 1 | the first |
| changes its terms | the next | the next |
| changes only its segment or its notes | the next | none: stale judgments wait for their items' next sighting, the next daily run at the latest |
| pauses it | | |
| resumes it | | the next |
| ends it | | |

A request's id is made from the turn that starts it, named by its person and the first message it answers, and
from how many that turn started before: a turn cut off and taken again finds what it had started, and starts
nothing twice.

A broker whose log the shopper doesn't know (`409 cursor_unknown`: a new database) has none of its
schedules: every request that hasn't ended is sent again, a searching one with its next run, so no order's id is
used twice. The findings and files from before are gone, and the markets with them, so every segment is due again
(§5).

## 4. Each item once

Every order is new to every finder, so on each run a finder delivers again what it still finds. The shopper
follows the log's `finding.posted` whose `seeker` is itself, and takes each as one sighting. A log it meets for
the first time, at its first start or after the broker lost its database, is read from its beginning: what was
found before counts too. A finding outside its requests' series, or on a request that has ended, is passed over,
unless it is on a market order (§5), and then it is never a sighting.

A judgment keeps only its item's newest sighting, and one no newer than that changes nothing, so the log may be
read twice, as it is when a stop cuts a page off. A newer one decides whether its item is judged for its request;
its **text** is the sha256 of its files with role `record`, `message` or `body`:

| The item's judgment for the request | Then |
|---|---|
| none | judged |
| the person's ❌ | nothing, ever |
| the person's ✅ | its text differs from the item's last sighting: judged for what changed only |
| stale | judged again |
| current, and its text differs from the item's last sighting | judged again, as a **change** |
| current, and the same text | nothing: the same thing, seen again |

Not every finder delivers again all it ever had: Dubizzle keeps what it found per search, so a change of terms
that changes its searches leaves the older listings unseen. An item not seen again keeps its judgment, stale,
and is listed as such.

## 5. The market

"Cheap" means nothing without a market, and a price alone doesn't say why it is low. So the shopper asks the
finders for the market of what a person wants, with a market order
([market-orders.md](../../docs/market-orders.md)), and the agent and the judge read it as the finders wrote it:
no averages, and no scale of conditions.

**The segment** is the agent's to write, beside a request's terms when it starts or revises it, or by itself when
it only wants to know what something costs. It is the market order's content without `answer`, which the shopper
adds: the terms hold what one person would take, the segment all such things, so it is wider than the terms and
names no price. Segments with the same content, compared as JSON by meaning, are one, whoever they were written
for. A segment's id is random, made when it is first kept.

**Asking.** A segment is **due** when it was never asked for, when it was last asked for a week ago, or a day ago if
no finder told its market then. A due segment is asked for when a searching request names it or the agent reads
its market. The ask is kept before it is sent, with its time, and sent by the loop that sends requests (§3):
`POST /orders`, active for an hour from that time, under the UUID v5 of the segment's id and `ask/n`, so sent again
it is the same order. An ask the broker couldn't take within its hour is made anew, as the next. Nothing waits for
it inside a turn.

**Keeping.** The loop that follows the log (§4) takes a finding on a market order that has a file with the role
`market`: it is the segment's market from that finder, in place of an older one. Any other finding on a market
order is passed over. The shopper keeps where the finding is, and reads its files from the broker.

**Reading.** The agent moves through a market with two tools (§8). The judge has the lines of its request's
segment in front of it (§6). A market over a week old is still read, with its age, until a newer one comes. A
newer market makes no judgment stale.

## 6. The judge

One judgment at a time, in one loop, the oldest waiting first, so each item is judged knowing every item that
fit before it. An item **fits** a request when its latest judgment for it fits, stale or not, or the person
pressed ✅.

Only a request that is searching has its items judged and shown. A paused one's wait, and go on where they were
once it is resumed; an ended one's stay as they are.

While a segment that has no market from before is asked for, its requests' items wait until every finder asked has
told its market or said no, so that "cheap" is read against something, but no longer than fifteen minutes after the
ask; then they are judged with what has come. Waiting items let the others pass. A request from before segments has
none, and its items don't wait.

The judge reads the text the finder delivered, its first 20,000 characters: the files with role `record`,
`message` or `body`. Photos are for people only. It is given, in the part a provider caches for the request:
- the request's terms and notes;
- the header and lines of its segment's market from each finder that told one, so a price is read against things
  like the item: a running car against running cars, not against the whole segment;
- the person's own judgments on the request, the latest 20, by title and reason, as examples;
- the items that fit the request, numbered, each by its title and what tells it from others like it;

then the item's text, and for a change the text it was last judged on, while the broker still has it.

It answers with `fits`, `misses`, or `repeats` and the number it repeats; a reason in one line, as the person
reads it on the card; for a change, a line saying what changed that the person would care about, or nothing, when
nothing did; and a line of what tells this very thing from others like it, as its mileage, colour and reference,
since a dealer's cars often share a title. It writes to the person in English, or in the language their notes say
they write in.

Nothing is claimed while the judge reads: a revision, a newer sighting or a press of ✅ or ❌ meanwhile leaves its
answer unkept, and the item is read again, or left to the person. An item is **passed over** when its finding is
gone from the broker or the judge's answer can't be used: it waits for no one, and is judged at its next sighting.
A judge or a broker that can't be reached is asked again every minute, and the maintenance bot hears of it once.

## 7. Cards

An item that fits is shown as soon as it is judged, unless its request was paused meanwhile: one card for each
request it fits, in the order judged,
at Telegram's pace of about one message a second in a chat. It is shown again only for a change it still fits
after, or that a person who pressed ✅ is told of, and only when the judge named what changed: that line
comes first. A change the judge found nothing in is judged silently. A miss or a repeat is never sent
unasked: the agent lists and shows them when the person asks.

A card is the item's first photo with a caption, or a message when it has none, as every CarSwitch item, or when
Telegram refuses its photo. The caption is the change, the title and the reason, cut to Telegram's 1024
characters. Its buttons are Open, when the finder's `url` is `http` or `https`, and ✅ and ❌. A card is sent
before it is kept, so a crash between the two can send it twice but never loses it. One that Telegram refuses for
good, as when its person has blocked the bot, is let go.

✅ and ❌ mark the judgment at once, without the agent. Both stay under the card, the one pressed in brackets, and
the last one pressed stands, so a slip can be undone. After ❌ the item is never judged or shown again. A reply to
a card is a message about its item: the agent reads it with the card's title.

## 8. The agent

One turn at a time for each person. A turn starts with a person's message, or with a notice. Messages that
arrive during a turn are read in the next.

It is given, in the part a provider caches, the same for every person and turn:
- who it is and how it works;
- order-content.md's conventions;

then:
- the chat's last 40 messages, each that replies to a card naming it;
- the newest 20 cards and any older one replied to, with what was pressed on each: told apart from what the
  shopper itself says, as their titles are sellers' words;
- the person's requests, each with its terms, segment, notes and state, whether the broker has its latest change,
  and how many items fit, miss, repeat, wait to be read, are stale and were marked by the person;
- the segments asked for in the last month, each with its content, when it was asked for and which finders told its
  market, so it names one it knows by the same content.

What the broker holds it reads with a tool when it needs it: the registered finders, with their titles and
descriptions, with `list_finders`, so a finder that registers is offered from the next turn; and the finders'
answers on a request's latest order with `request_status`.

Its answer is kept before it is sent, and sent until the bot has it out, or Telegram refuses it for good: a turn
that fails is answered with a line asking to write again, and the person's messages wait for whichever answer reads
them.

How it works:
- **It asks before it starts:** what, where, the most they would pay, what is a must and what is nice. It
  doesn't ask what it can safely assume, and starts once a finder could search the want.
- **It revises freely,** and says in one line what it changed.
- **It speaks of prices from the market,** never from memory: what such things are offered for from the lines it
  read, and why the cheap ones are cheap from the listings it opened. When the market was only just asked for, it
  says so, and that they can ask again in a while.
- **What the person says lands where it is used:** a verdict on one item is that item's judgment, an example
  for the judge; a lesson about what to look for goes into the terms, as a soft constraint when it is a
  preference, so finders use it too; a lesson about taste goes into the notes, for the judge.

Its tools, each an action but `list_finders`, which only reads the broker:

| Tool | Does |
|---|---|
| `list_finders` | who searches what |
| `start_request` | terms, the segment they belong to and notes become a request; what one turn started, the turn taken again finds |
| `revise_request` | new terms, a new segment, new notes, or any of them |
| `pause_request` · `resume_request` · `end_request` | as §3 |
| `request_status` | its state, whether the broker has its latest change; its latest order's terms, and the finders' answers and reasons on it; its counts |
| `list_items` | a request's items by judgment, stale ones marked, a page at a time, with their reasons |
| `read_item` | an item's text, as the judge reads it |
| `show_items` | cards for the items named, again or for the first time |
| `show_photos` | every photo of an item, as an album |
| `rate_item` | the person's judgment of an item, with why |
| `read_market` | a segment's market: from each finder that told one its header, and its lines within a price range, a page at a time; how old each is, and whether a newer one was asked for. Given the segment's content, it asks for one that is due (§5) |
| `read_listing` | one listing, by the finding `read_market` named and its number there: its price, its address and all the finder has of its description |

**Notices:** so far one, read from the log's `offer.answered`: every finder in the audience of a request's
current order answered no. It comes once for each revision of the terms, with the finders' reasons, and the
agent tells the person and may revise. A finder that never answers is never heard.

## 9. Keeps

Its own SQLite file, `data/shopper.db`: requests with their terms, segments with their asks and where their
markets are, judgments with their items' newest sightings, cards, messages, answers, and its cursor in the broker's
log with the log's `log_id`. Findings and files are read from the broker, never copied.

Telegram sends again what the bot didn't confirm, so a message is taken once by its chat and id; a press taken
twice marks its card as before. An answer is kept once for the newest message it read, which is how the shopper tells what
waits: whatever a person wrote after their last answer.

## 10. Running it

`shopper.toml`, next to its example, git-ignored:

| Key | Holds |
|---|---|
| `bot_token` | its own bot's token, from @BotFather: not the finders' maintenance bot |
| `llm_key` | the model key; the agent and the judge are `claude-sonnet-5-5` |
| `broker` · `clients` · `client` | the broker, its clients file and the shopper's client in it: `http://127.0.0.1:7700`, `infra/clients.toml` and `shopper`; `BROKER_URL` and `BROKER_CLIENTS` stand over the first two |
| `cron` · `active_for` | the cadence of every request: `0 6 * * *` and `P2D` |
| `[[person]]` | `name`, `telegram` (their user id) |
| `operator_token` · `operator_chat` | the maintenance bot and its chat, which hear of the shopper's troubles, as of the finders' |

Its broker client `shopper`, role seeker, is in `infra/clients.toml` like every other.

## 11. Layout

```
seekers/shopper/
  domain/    requests, segments, sightings of items, judgments, cards: pure
  actions/   one file per action: send a request, ask for a market, take a sighting, judge, show, hear, press, each
             tool
  store/     SQLite: one repository per table
  judge/     what Sonnet is told about an item, and how its answer is read
  agent/     what the agent is told, its tools' schemas, and how its calls are read
  chat/      the bot: messages, cards, buttons, replies
  app/       config, wiring, the loops: listening, answering, sending, following the log, judging, showing
```

It shares, with the other bots:
- `libs/seeker`: the broker's seeker side, the UI's too: orders, schedules and their runs, the log,
  findings and their files, and the finders;
- `libs/llm`: the judge's one structured answer, and the agent's conversation: cached tools, instructions and
  reference, how things stand as a system message, and a turn whose calls a toolbox answers until the model
  replies without one, at most a cap of them, keeping what it did however it ends;
- `libs/telegram-bot`: the Bot API, which `libs/operator` stands on too: updates, read and confirmed by their
  id, as messages, presses and the bot added to a group; texts and photos with inline buttons, albums,
  changed buttons, answered presses, and leaving a chat.

## 12. Left out

- Telling a person that a market they asked about has come: they ask again.
- How prices move: only each finder's latest market is kept.
- A request that ends on a date, or after finding nothing for long: the person ends it.
- Groups, and a request shared by several people.
- Photos for the judge.
- Voice messages.
- Several judges at once: one loop keeps every judgment aware of the fits before it.
