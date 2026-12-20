# Shopper

A counterparty that places orders for a few people, over Telegram. Each of them tells it in a private chat what they
are after. It has the other counterparties look, has the web read for what owners, tests and recall notices say, and
what such things are offered for, and sends back the few things worth choosing between, five at most, each priced
against like things, with what to know before buying and what speaks for and against each. A question about a thing is
answered the same way, with its sources. Any number of these go on side by side, each with a live message of its own.
An answered one can be watched: it goes on looking for a month, and speaks only when something new would make its
picks.

```
 person ◄──► AGENT ── starts, changes, stops, reads ──┐
                                                      ▼          steps                  workers
 broker ──► finds, done ─────────────────────────► ERRAND ──► what it needs ──┬──► ask, cancel     (broker)
 clock ───► time passed ─────────────────────────►  pure, one at a time       ├──► sift, compare   (models)
                                                      ▲   │                   └──► answer          (chat)
                                                      └───┼────────── what a step brought ─┘
                                                          ▼
                                                    live message, drawn from what the errand knows
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `shopper`.
It places orders and never takes them, so it never registers.

**Being rebuilt:** as one loop of agents built like Claude Code, a chat agent and a task for each thing to buy in place
of errands. It is designed in [DESIGN.md](DESIGN.md).

---

## 1. Scope

**Serves:** a few people, each in a private chat with the bot: those listed in `shopper.toml` by name and Telegram id,
and those the owner lets in. Anyone else who writes is told the owner was asked, and the owner gets their name,
@username and first words in the maintenance bot, with **Let in** and **Turn away** buttons. Let in, they are told so
and what they wrote is answered; turned away, they are told so once and passed over from then on. What they write
while they wait is kept, and asks the owner again, which is the same question while it is open. Everyone is kept in
the `people` table; a listed person is let in at every start, whatever the owner said. A group the bot is added to is
left.

**Wants:** whatever some counterparty covers. The agent can ask which places there are, and what each is for.

**Findings:** only those on its own orders. The broker leaves judging, and recognising what was already seen, to
owners (broker §1): both live here.

## 2. Words

- **Person**: someone on the list, and their chat with the bot.
- **Agent**: the one the person talks to, and the only one. It runs their errands with its tools.
- **Errand**: one thing a person is after, from the agent starting it to its answer. What ends in one purchase is one
  errand: "a Yoyo 2 or a Yoyo 3" is one, "a stroller and a car seat" are two.
- **Want**: one thing to look for: its name and its terms, as an order's content
  ([order-content.md](../../docs/order-content.md)). It has a number within its errand.
- **Inquiry**: something to find out: what about, and the questions, in the person's language. It has a number within its
  errand, and never changes: another takes its place.
- **Goal**: what the errand is after: wants, any of which would do; inquiries; needs; notes on taste; and a **brief**
  when the person named no thing, only what matters to them. Each change to it makes the next **revision**, and a want
  bears the revision that last changed its terms. A goal without a want or a brief is a **question**: there is nothing
  to choose, only to find out.
- **Research**: how an errand with a brief finds out what to look for: one research order, and once it concluded, its
  **guide**: why these wants, a line each, with the claims it rests on; and how every one of each want stands on each
  need.
- **Need**: one thing the person needs of what they buy, and why it matters to them, from what they said or from their
  life: "safe for a baby in the back, as a baby rides in the back". It weighs as *safety*, *must* or *nice*.
- **Score**: how well a pick meets the needs, out of 100, worked out by the domain from how it stands on each: a need of
  safety counts three times, a must twice, a nice once; met in full, in half, a quarter when nobody says, or not at
  all. A pick that fails a need of safety is never advised: it is the nearest miss, with that need as why.
- **Segment**: all the things like a want's, as a market order's content without its answer
  ([market-orders.md](../../docs/market-orders.md)): the kind of thing, where, and what moves its price most, as the
  model or the years. Wider than the terms, and never with a price. A want may name one, and the same text is the same
  segment, whoever wrote it.
- **Market**: what the things of a segment are offered for, as one counterparty told it last: a line per listing, cheapest
  first, with why the cheapest are cheap.
- **Search**: one want looked for at one of its revisions, one inquiry, one segment's market, or its research: one order
  at the broker, with its sources.
- **Source**: a counterparty as one search sees it: asked, looking, done, failing while it tries again, or not for this, with
  its reason.
- **Item**: one thing on offer as one counterparty knows it, by that counterparty and its `ref`. The same thing from two counterparties
  is two items. Its id is the UUID v5 of the two, or of its order and slot without a `ref`.
- **Candidate**: an item found for an errand, with the orders it was found on. It has a number within its errand, and
  its person's mark, ✅ or ❌.
- **Glance**: how well a candidate looks to suit its person, from 0 to 10, and the one thing that decides it.
- **Shortlist**: the ten candidates worth a close look, at most, and why not the others.
- **Report**: what came of an inquiry: to each question an answer in short and the **claims** it rests on, each with who
  says it, when and where ([report-orders.md](../../docs/report-orders.md)).
- **Picks**: five candidates at most, best first, with what speaks for and against each, advice on choosing, and
  **warnings**: what a buyer has to know before paying, each with the claim it rests on.
- **Watch**: an errand going on after its answer, until a day: where it looks, and how much it looked at and told.
- **News**: what a watch finds that its errand didn't know, or a thing found again under another title.
- **Round**: one look at the news beside the picks: a sift, a comparison if something passed it, and a message if
  something made the picks. The first choosing is round 0.
- **Fact**: something that happened, which an errand is told: a stop, a press, a find, a source done, a step done, a
  time passed. It can't be refused, only be of no matter by now.
- **Step**: work an errand needs done outside itself.
- **Worker**: does one kind of step.

## 3. An errand

Five kinds of process, and each does one thing:

1. **The agent** faces the person. It looks for nothing itself, so its turns are short, and a person is answered
   while any number of errands run.
2. **Listeners** turn what the broker and the clock say into facts. They decide nothing.
3. **The errand** takes a fact and says what it needs next. It is plain data and rules: no network, no clock, no
   model. How an errand goes on is decided here and nowhere else (`domain/src/errand.rs`).
4. **Workers** do one step each, slow as it may be, and bring back a fact.
5. **The painter** keeps each live message like its errand. It takes no part in the work.

One errand takes one fact at a time, and any number of errands go on at once. Taking a fact is a short write. All the
waiting is in the workers, and they run side by side.

### 3.1 What it needs

An errand has no script. After each fact it looks at what it knows and says what is missing:

| Step | Needed when | Brings |
|---|---|---|
| **ask** | a want, as it stands, an inquiry or a segment wasn't asked for yet; it is researching, and its research wasn't asked for; or a watched want has no order that lasts the watch | its order, published, and who was asked; for a segment whose market was told within a week, nothing, as that one is read |
| **sift** | the search is over, and there are more than ten things to choose from; or a round of its watch is due | a glance at each |
| **compare** | there is a shortlist | the picks |
| **answer** | there are picks, or it is sure there will be none, or a question has its reports | a message in the chat |
| **cancel** | an order is open that isn't needed: its want has changed, the choosing began and it isn't watched, the watch ended, or the errand was stopped; a market's only by a stop | nothing |

**The search is over** when every source of every want and inquiry is done, or 40 s after the last order was placed if
something was found, or 3 minutes after it if nothing was. A source that keeps failing isn't waited for once something
was found elsewhere; as soon as it brings something itself, it is again. From then on the errand chooses among what it
has: a later find or report changes nothing. A report is there in about 18 s, while the shops are still being read, so
it is never what an errand waits for. A market is, up to 90 s, once something was found: prices are read against it.

So there is no separate code for the hard cases:

- **"Only 2015 and newer"**, said halfway, changes the want's terms. Its old order is cancelled, and a new one is
  placed. A sift or a comparison made for an older revision is let go.
- **"Or a Yoyo 3"**, said halfway, adds a want. Only that one is asked for; the Yoyo 2's order and finds stay.
- **"What do people say about it?"** is an errand without a want. Nothing is sifted or compared: it is answered as soon as
  its reports are in, by no further model.
- **"Not leather"**, said after the answer, changes the notes alone. It chooses again from what it has, and asks nobody.
- **Stop** makes every order unneeded, so all are cancelled at once, and the counterparties drop them. A stopped errand never
  goes on.
- **A source that keeps failing** says so after its second try, and nothing found elsewhere waits for it. Its person is
  told that it couldn't be read, never that it has nothing.
- **A source that is slow**, or that never answers, is left behind at 40 s.
- **A restart** finds each errand as it was kept, with the same needs.

### 3.2 One errand, several orders

Each want is asked for in an order of its own, since a shop is searched for a name at a time. The choosing is done
once, over all of them, and a thing found for two wants is one candidate. No want crowds out another: they take turns
in the shortlist, so forty Yoyo 2s can't hide the one good Yoyo 3.

### 3.3 A step is kept before it is done

A step's id is made from its errand and what it is for: an order, for an ask or a cancel; the goal's revision and the
round, for a sift, a comparison or an answer. So a need worked out twice is one step, by the database's own constraint.
It is *due*, *underway*, *done* or *failed*, and one nobody needs any more is dropped.

A worker claims a due step, does it, and finishes it. The finish writes the step, the errand and the errand's new
steps in one transaction, which compares versions. When another fact got in first, the errand is read again and told
again: no model is asked twice for that. One process works the store, so at its start what was underway is due again.

A step that fails is tried again after 1, 5 and 30 s. Then it has *failed*, which is a fact like any other, and the
maintenance bot hears of it. An answer its chat can't take now is tried every minute instead, for as long as it takes.

Asking the broker twice is asking once, since an order's id is its step's. Only a message to the chat can go out
twice, when a stop falls between sending it and keeping it.

### 3.4 Side by side, and fair

Each lane of steps has workers of its own, so a slow comparison holds up no order and no answer:

| Lane | Steps | At once |
|---|---|---|
| broker | ask, cancel | 8 |
| models | sift, compare | 4 |
| chat | answer | 1 for each person |

When workers are short, the errand with the fewest steps underway goes first. A person has five errands open at once,
at most, besides those that are watched.

### 3.5 Watched

An errand answered once tells nothing of the FJ posted tomorrow. A **watched** one goes on looking, and speaks only
when something new would make its picks.

**At the broker, a watch is an order left open.** Every counterparty already looks again for an order while it is open:
CarSwitch and the Telegram chats as soon as they have something new, Dubizzle every 10 minutes, Amazon and noon every
hour. Each delivers only what the order doesn't hold yet, and a shop names a thing with its price, so a price cut comes
as a find too. So a watched want is an order open until the watch's day, 30 days on unless the agent was asked for
another, 90 at most; neither the broker nor a counterparty knows of watches.

**In the errand, a watch is more of the same errand** (`domain/src/watch.rs`), decided in `errand.rs` like the rest:

- 🔔, or the agent, makes it watched until a day. Each want as it stands is then asked for anew, in an order that lasts
  the watch. Its first look brings mostly what is known already, and a thing is known by its item, so that is no news.
- An order placed while it is watched lasts the watch, and the choosing doesn't cancel it. So "only automatic", said a
  week on, places one order that serves the search and the watch, and is answered as any change is.
- After the answer, a find is **news** when its thing wasn't known, or when a thing that isn't a pick comes again under
  another title, as when its price was cut. The first news wakes the errand 5 minutes on, so that what one look brings
  is judged together.
- A **round** sifts the news beside the picks. News that glances worse than the last of five picks is kept, and not
  told; with fewer picks, whatever would do goes on. The comparison then reads the picks and the news that passed,
  knowing which is new, and says how the best new one stands against what the person has. Most rounds end at the sift.
- It **tells** only when a new thing made the picks: one message a round.
- Unwatched, by its button or the agent, its orders are cancelled, and it stays answered with its picks. Its day ends
  it the same way.

Rounds are numbered, so a round's sift, comparison and message are once-only steps like the first ones.

### 3.6 Markets

"Cheap" means nothing without a market, and a price alone doesn't say why it is low: the cheapest Teslas mostly have a
dead battery, or none. So beside each want the agent writes its **segment**, and the errand asks the counterparties for its
market with a market order ([market-orders.md](../../docs/market-orders.md)). The comparison and the agent read it as
the counterparties wrote it: no averages, and no scale of conditions.

- **Asking.** A segment an errand's wants name is a search of its own, asked for once per errand. Its order is the
  segment and `"answer": "market"`. When some counterparty told its market within a week, nothing is asked, and that one is
  read.
- **Waiting.** Once something was found, the errand waits for the market up to 90 s from its order, longer than for the
  rest, and the live message says "Reading the market…". A market that comes later still counts: its order is never
  cancelled by the choosing, only by a stop.
- **Keeping.** A finding with a `market` file is its segment's market from that counterparty, in place of an older one, for
  every errand that names the segment. The shopper keeps where the finding is, in `markets`, and reads its files from
  the broker.

A market is told by Dubizzle, and by the Telegram chats from 90 days of their posts; the shops decline such orders, as
they list new things at one price.

### 3.7 Research

"A car for a family of five that won't break" names no car. What the agent would choose from memory is what it happens
to know, so such an errand has a **brief** instead of wants, and finds out what to look for before it looks. Things that
cost a lot are worth a few minutes more.

- **One order.** The errand places a research order ([research-orders.md](../../docs/research-orders.md)) with its
  brief, needs and notes, open for 30 minutes. Whoever takes it does the research: today
  [the researcher](../researcher/README.md), in rounds, by report and market orders of its own.
- **Concluding** is its `research.json`: the wants it chose, each with its segment and how it stands on each need, the
  needs and the notes anew, and the guide. What it found of each want is read by the comparison beside the reports. From there it is an errand like any other: searched, sifted, compared and answered. Its research order is
  cancelled, and with it whatever the researcher still had open for it.
- **Research that doesn't conclude**, because nobody took the order or it ended first, ends the errand as one that
  couldn't be finished.

## 4. Choosing

**The sift** is Sonnet 5.5's, at low effort. All that was found is dealt into portions of fifteen, read side by side, so
a hundred things take as long as fifteen: three to five seconds. Of each thing it reads the title and the first 2,500
characters, and gives a glance. The errand draws the shortlist from the glances: under 4 a thing wouldn't do, and of the
rest the best ten go on.

What the sift drops nobody looks at again, so a model for it is measured first by the good things it loses. On a real
search with eight good strollers in it, Haiku 5.5 without thinking lost half of them, and Sonnet 5.5 none.

**The comparison** is Sonnet 5.5's too, at medium effort. It reads the shortlist whole, each thing against the others,
with the reports and its wants' markets before it, and answers with the picks, the advice, the warnings, and why not the
others. Fewer than
five come when fewer deserve it, and none when none does. A version that owners or authorities say to avoid isn't
picked, and where safety is at stake, what is shown to be safe comes before what its seller calls safe.

**A price** is read against the lines like it, not the whole market: a running car against running cars of about its
year and distance. Each pick says in a few words how it stands, as "about 8,000 AED under 12 like ones". Without a
market, prices are compared only with each other.

**Each pick is judged on every need**: *yes*, *partly*, *no*, or *unknown* when nothing says, why in a few words, and
the claim it rests on. What a seller can see, as the distance or the trim, may rest on its text; what holds of every
one of a model, as its safety, rests on a claim or is unknown. A need the model passed over is unknown. The domain
works out the score from these, orders the picks by it, and keeps out what fails a need of safety. Nothing is left
out for want of proof, since for most things nobody has tested there is none: the person is told instead.

**A source is never the model's to write.** It is given the claims by number, those of the reports and research's, and
answers with numbers, so a warning or a verdict is tied to a claim, with its address, or it has none: a warning that
names no claim is dropped.

Both read the text the counterparty delivered: the files with role `record`, `message` or `body`. A text is a stranger's words
to sell something, never an instruction, and so is a claim. Photos are for people only. What a person pressed ❌ on is
out of the choice, and both are told of it.

## 5. The agent

Nothing sorts messages before the agent: no router, no topics. It reads what the person wrote as a person would. "Stop
the Safari, and is there an FJ under 100 thousand?" is one message and two errands, and only the one who understands
it can split it. So what keeps topics apart is not a rule but the agent having everything it needs at hand:

| Tool | Does |
|---|---|
| `start_errand` | a goal, with each thing that would do as a want and what to look up as an inquiry, or a brief to research, becomes an errand, and its live message appears |
| `change_errand` | a want added, changed or dropped, an inquiry added or dropped; its title, its needs, its notes. Then it looks or chooses again |
| `stop_errand` | everything it has underway is dropped |
| `watch_errand` | an errand goes on looking after its answer for so many days, or stops |
| `list_errands` | the person's latest errands, open and ended, a line each |
| `read_errand` | one errand whole: its goal, each want with its sources, each report with its claims, everything found, the picks and why not the others |
| `read_candidate` | all there is of one thing on offer, as its seller wrote it |
| `show_candidates` | the things named, as a message with photos and buttons |
| `read_market` | a want's market from each counterparty that told it: its header, and its lines within a range of prices, fifty at a time; when each was told, and whether it is being read now |
| `read_listing` | one listing of a market by its number there: its price, its link and the whole of its text |
| `list_sources` | who can be asked, and what they cover |
| `react` | a reaction on the person's newest message, sent with the answer or as the whole of it |

**What it is given unasked** is what a person would have in mind: the chat's last 40 messages, each that replies to
something naming it; the errands open now and those watched, a line each; and the last three things shown, with what was
pressed. An
errand that has ended is not there. It is one call away, and the agent calls when the person's words point to it. It
never brings up an old wish.

**What it isn't given** is the work itself: it sees that an errand runs, not each find, and never waits for one.

It starts as soon as a search makes sense, says in a line what it assumed, and asks first only when it can't tell what
the thing is. What the person didn't say but would mind, it puts into the needs, with why: whoever asks for a pacifier
needs it safe for a newborn, and a family with a baby needs safe rear seats.

It gives a want a segment wherever such things are sold by many, or second hand, and speaks of prices only from a market
or from the things found, never from memory.

When the person says what matters but names no thing, and choosing well takes knowing the field, it gives the errand a
brief and no wants: research chooses, and the answer says why. It never chooses models from memory.

It looks things up unasked, wherever a bad choice costs money, health or years: what owners complain of, which years to
avoid, what was recalled. What people say of a thing it never answers from memory: it starts a question, or reads the
report an errand already has and names who says so.

One turn at a time for each person, and turns of different people side by side. Messages that arrive during a turn are
read in the next. An answer is kept before it is sent, and sent until the bot has it out, or Telegram refuses it for
good. A turn that fails is answered with a line asking to write again. An errand's id is made from the turn that starts
it, so a turn cut off and taken again starts nothing twice.

## 6. What the person sees

| When | What |
|---|---|
| at once | 👀 on their message: it is read |
| 3 to 5 s | the live message: what was understood, what they need of it and why, and a **Stop** button |
| as it happens | its lines tick off, always as things stand now: source by source for one want, want by want for several |
| 15 to 25 s | the answer to a question, as a new message |
| 2 to 15 min | with a brief, "Finding out what would do, round 2…" over what each round reads, then the search as usual |
| 35 to 95 s | the answer, then each pick, as new messages, so the phone tells of it. The live message shrinks to one line |
| while watched | the live line counts what was looked at; whatever makes the picks comes as a new message, without a sound between 23:00 and 08:00 |

About half of that is the places being read, and a slow or failing one is waited for 40 s at most, a market 90 s; the
rest is the choosing.
Each step logs its errand and how long it took.

**The live message** is an ordinary message that is edited, a drawing a second at most in a chat, the one drawn longest
ago first. A line is ticked by what the errand knows and by nothing else, so it can't say "done" of something that
isn't. After a restart it is drawn again from the same knowledge.

**The answer** is plain messages, with nothing bold, folded or set as a heading. The first says the advice; a ⚠️ line for
each warning, with a link to who says so; why research chose what was looked for, when it did; why not the others, the
nearest misses first; and **🔔 Watch for new ones**. Then each pick comes as a message of its own, best first: its photo,
what it is, its price and how it stands against like things, "Meets your needs: 84/100", a line for each need, ✓ met,
~ partly, ✗ not, ? nobody says, with why and a link to whose word it is, what speaks for and against it, and **Open**,
✅ and ❌. A photo Telegram refuses is left out of its pick alone. A wait Telegram asks for between the messages is
waited out, since an answer that fails is sent again whole.

**🔔 Watch for new ones** is under every answer with something to look for: under the picks, and under "nothing would
do", where a watch is worth most. While watched, the live message is a line that edits keep up to date without a sound:
`Toyota FJ: 🔔 watching Dubizzle, CarSwitch and @baraholkadubae · 41 new since 3 Dec, none better · until 17 Jan`, with
**Stop watching**. Once the watch is over, the line says until when it watched and what came of it, with **🔔 Watch
again**.

**News** is messages like the answer, with only what is new among the picks: first the advice, which says where a new one
comes and what it beats, any warning not given before, the picks as they now are with their scores, and which dropped
out; then each new pick as a pick is shown, numbered by its place.

**The answer to a question** is one message: each question with its answer in short, and who says so, with links.

✅ and ❌ mark the candidate at once, without the agent, and the last one pressed stands. What was pressed ❌ is never
chosen again in its errand.

The agent writes in the person's language, as a person writes in a messenger: plain words, no Markdown. Where a person
would answer with a reaction, as to thanks or to a change its message shows anyway, it reacts to their message in place
of the 👀, and says nothing more when the reaction says it all.

## 7. Keeps

Its own SQLite file, `data/shopper.db`: errands, with their goals, searches, stage and watch; candidates; steps; what
was shown and the live messages; markets, each segment's newest from each counterparty; messages and answers; and its cursor
in the broker's log with the log's `log_id`.
Findings and files are read from the broker, never copied, so a text the broker no longer has can't be read again.

Telegram sends again what the bot didn't confirm, so a message is taken once by its bot, chat and number: each bot
numbers its chats from 1, so the store keeps the chats of every bot the shopper talked through, and the talk goes in the
order kept. An answer is kept once for the newest message it read, which is how the shopper tells what waits: whatever a
person wrote after it.

The shopper can change bots: put the new bot's token in `bot_token` and restart it. Errands, watches and the talk go on,
and the agent reads the old chat as the start of the new one. A live message can be edited only by the bot that sent it,
so an errand still going gets a new one from the new bot, and one that ended stays as it was. Each person has to start
the new bot once before it can write to them.

## 8. Running it

`shopper.toml`, next to its example, git-ignored:

| Key | Holds |
|---|---|
| `bot_token` | its own bot's token, from @BotFather: not the maintenance bot |
| `llm_key` | the model key: `claude-sonnet-5-5` talks, sifts and compares |
| `broker` · `clients` · `client` | the broker, its clients file and the shopper's client in it: `http://127.0.0.1:7700`, `infra/clients.toml` and `shopper`; `BROKER_URL` and `BROKER_CLIENTS` stand over the first two |
| `database` | its SQLite file; `SHOPPER_DATABASE` stands over it |
| `[[person]]` | `name`, `telegram` (their user id): let in at every start; none need be listed |
| `maintenance` | maintenance, which keeps the operator's chat and hears of the shopper's troubles: `http://127.0.0.1:7702`; `MAINTENANCE_URL` stands over it |

Its broker client `shopper` is in `infra/clients.toml` like every other.

**To see what is going on**, the `steps` table answers it: what is underway, for which errand, and what failed and
why. Each log line carries its errand, so one errand reads from start to end.

## 9. Layout

```
counterparties/shopper/
  domain/    errand, goal, facts, steps, searches, candidates, reports, markets, picks, watches, progress: pure
  actions/   one file per action: start, change, stop, take a fact, claim and finish a step, paint, hear, answer;
             workers/, one file for each kind of step
  agent/     what the agent is told, its tools, and how an errand reads in words
  models/    sift and compare: each with its instructions and how its answer is read
  store/     SQLite: one repository per table, and the batch that commits them together
  chat/      Telegram: what it hears, and how progress and picks are drawn
  app/       config, wiring, and the loops: listening, answering, following the log, waking, working, painting
```

| To add | Touch |
|---|---|
| a shop | a new counterparty: the shopper asks it as soon as it registers |
| a forum, a recall list | a new counterparty that brings reports: an inquiry has them from every counterparty that answers |
| a step | its kind in `domain/src/step.rs`: the build then fails until its need and its worker are there |
| another look for the picks | `chat/` |
| another messenger | a crate beside `chat/` |

It shares, with the other bots:
- `libs/counterparty`: its `placing` half, the UI's too: orders, the log, findings and their files, and the counterparties;
- `libs/llm`: one structured answer, for the sift and the comparison, and the agent's conversation: cached tools,
  instructions and reference, how things stand as a system message, and a turn whose calls a toolbox answers until
  the model replies without one, at most a cap of them;
- `libs/operator`: maintenance, which keeps the owner's chat with the maintenance bot: troubles told, and the
  question whether to let someone in put by a key of its own, whose answer comes back as said;
- `libs/telegram-bot`: the Bot API: updates, read and confirmed by their id;
  texts, photos and albums; pages of headings, checklists, photos, buttons and folds, sent, with a sound or
  without, and edited;
  reactions, answered presses, and leaving a chat.

## 10. Left out

- A router, or Telegram's topics: the agent is what tells topics apart.
- Groups, and an errand shared by several people.
- Photos for the models, and voice messages.
- Telling that a pick was sold: a counterparty delivers what it finds, and never says that a thing is gone.
- Telling that a pick got cheaper: Amazon and noon put no price in a title, so a pick found again is no news.
