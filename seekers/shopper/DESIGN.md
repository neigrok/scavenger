# Shopper: errands side by side

A proposal. What runs today is in [README.md](README.md); each part of this moves there as it is built.

A person asks for a Super Safari, then for an FJ Cruiser while the first is still being looked for. Both go on at
once, each with its own live message, and each ends in at most five picks. Neither waits for the other, mixes with
the other, or can break the other.

---

## 1. What holds searches up today

Measured on 2026-12-17:

| Where | What happened |
|---|---|
| The judge reads one item at a time, for everyone | The Patrol was asked for at 07:05:31, and its first item was read at 07:05:59, once the last Super Safari was done |
| A finder works through one order at a time | Dubizzle took 14 s to answer the Super Safari, since it was still delivering Corollas. It answers in 2 to 8 s otherwise |
| A stop doesn't reach the broker | Those Corollas had been stopped 18 s before the Super Safari was asked for. Their order stays open until 19 December |
| The agent takes one turn at a time for a person, and reads all their searches in it | "Find it", said of the Super Safari, started an old Corolla search |

So the bot and the finders both need dividing: the same way, for the same reason.

## 2. Words

- **Agent**: the one the person talks to, and the only one. It runs their errands with its tools.
- **Errand**: one thing a person is after, from the agent starting it to its answer, and on while it is watched. A
  question that takes looking up is one too. It takes the place of a request.
- **Want**: one thing to look for: its terms, as an order's content. It has a number within its errand, and each change
  of its terms makes its next revision.
- **Goal**: what the errand is after: one **want** or several, any of which would do; **checks**; and notes on taste.
  Each change to it, a want's included, makes the next **revision**.
- **Check**: one thing a careful buyer would verify here, and why: "0–3 months, as the baby is newborn". It weighs as
  *safety*, *must* or *nice*.
- **Source**: a finder, as one want sees it: asked, looking, done, or not for this.
- **Candidate**: one thing on offer, found for an errand, with the wants it was found for.
- **Report**: what is known and said about a thing, each line with who says it.
- **Picks**: at most five candidates, best first, with what speaks for and against each.
- **Fact**: something that happened, which an errand is told: a change of its goal, a stop, a press, a find, a source
  done, a step done, a time passed.
- **Step**: work an errand needs done outside itself: ask a model, the broker or the chat.
- **Worker**: does the steps of one kind.

## 3. The shape

```
 person ◄──► AGENT ── starts, changes, stops, reads ──┐
                                                      ▼          steps                  workers
 broker ──► finds, done ─────────────────────────► ERRAND ──► what it needs ──┬──► sift, compare          (models)
 clock ───► time passed ─────────────────────────►  pure, one at a time       ├──► ask, inquire, cancel   (broker)
                                                      ▲   │                   └──► answer                 (chat)
                                                      │   │                                │
                                                      └───┼────────── what a step brought ─┘
                                                          ▼
                                                    live message, drawn from what the errand knows
```

Five kinds of process, and each does one thing:

1. **The agent** faces the person. It understands, talks and manages the errands; it looks for nothing itself, so its
   turns are short, and a person is answered while any number of errands run.
2. **Listeners** turn what the broker and the clock say into facts. They decide nothing.
3. **The errand** takes a fact and says what it needs next. It is plain data and rules: no network, no clock, no
   model. How an errand goes on is decided here, and nowhere else.
4. **Workers** do one step each, slow as it may be, and bring back a fact. They know nothing of the errand around it.
5. **The painter** keeps each live message like its errand. It takes no part in the work.

**One errand takes one fact at a time; any number of errands go on at once.** Taking a fact is a short write, so it
holds nobody up. All the waiting is in the workers, and they run side by side.

### 3.1 One errand, several orders

"A baby stroller, Yoyo 2 or Yoyo 3" is one errand with two wants, and each want is asked for in orders of its own. A
shop is searched for a name at a time, and a Yoyo 2 has its own price and its own complaints; but only one stroller
will be bought, so the two meet in one answer.

- **An order belongs to a want, the answer to the errand.** Sources, orders and what they bring are kept by want. The
  sift and the comparison are made once, over all of them.
- **A thing found for both wants is one candidate.**
- **No want crowds out another.** The sift takes a share from each, so forty Yoyo 2s can't hide the one good Yoyo 3.
- **The choice between wants is part of the advice**: "The Yoyo 3 is 600 AED dearer, and what it adds is the newborn
  set. If you have one, take the Yoyo 2."
- **A want that brought nothing is said so**, beside the picks of the others.

What ends in one purchase is one errand. "A stroller and a car seat" are two things to buy, so they are two errands,
each with its picks. The agent tells them apart, as it understands what was said.

### 3.2 Needs are worked out, not scheduled

An errand has no script. After each fact it looks at what it knows and says what is missing:

| Step | Needed when | Brings |
|---|---|---|
| **ask** | a want's revision wasn't asked for yet | its orders: things, their market, a report on their kind |
| **sift** | every source of every want is done, or 40 s passed and something was found | the ten candidates worth a close look, at most, over all wants |
| **inquire** | the sift is done | orders: a report on each thing sifted |
| **compare** | the reports and the market are in, or 30 s passed | the picks |
| **answer** | there are picks | a message in the chat |
| **cancel** | an order is open that no want of the errand needs | nothing |

So there is no separate code for the hard cases:

- **"Only 2015 and newer"**, said halfway, changes the want's terms. Its old orders are no longer needed, so they are
  cancelled; new ones are, so they are placed. A sift or a comparison made for an older revision is let go.
- **"Or a Yoyo 3"**, said halfway, adds a want. Only that one is asked for: the Yoyo 2's orders stay open, and what
  they brought stays. "Forget the Yoyo 2" cancels its orders, and its candidates go.
- **Stop** makes every order unneeded, so all are cancelled at once, and the finders drop them.
- **A source that fails or is slow** leaves its line empty. The others are compared without it, and the answer says so.
- **A restart** finds each errand as it was kept, with the same needs.

### 3.3 A step is kept before it is done

A step's id is made from its errand, its kind and what it is for: a want and its revision, for its orders, and the
goal's revision, for a sift, a comparison or an answer. So a need worked out twice is one step, by the database's own
constraint. A want that didn't change isn't asked for again, and one changed back to what it was is. Its states are *due*, *underway*, *done* and *failed*.

A worker claims a due step, does it, and finishes it. The finish writes the step, the errand and the errand's new
steps in one transaction, which compares versions. When another fact got in first, the errand is read again and told
again: that costs nothing, since no model is asked twice. One process works the store, so at its start what was
underway is due again.

A step that fails is tried again after 1, 5 and 30 s. Then it is *failed*, which is a fact like any other, and the
maintenance bot hears of it.

Asking the broker twice is asking once, since order ids come from step ids. Only a message to the chat can go out
twice, when a stop falls between sending it and keeping it, as today.

### 3.4 Side by side, and fair

The agent's turns are apart from all steps: one at a time for a person, whose chat is one talk, and side by side for
different people. Each kind of step has workers of its own, a fixed number of them, so a slow comparison holds up no
order and no answer:

| Workers | At once |
|---|---|
| sift, compare | 4 |
| ask, inquire, cancel | 8 |
| answer | 1 for each chat |

When workers are short, the errand with the fewest steps underway goes first, so a large errand can't starve a small
one. A person has five errands open at once, at most; a sixth is offered to them once one ends.

## 4. The agent runs the errands

Nothing sorts messages before the agent: no router, no topics. It reads what the person wrote as a person would, and
acts on it. "Stop the Safari, and is there an FJ under 100 thousand?" is one message and two errands, and only the
one who understands it can split it. So what keeps topics apart is not a rule but the agent having everything it needs
at hand:

| Tool | Does |
|---|---|
| `start_errand` | a goal, with each thing that would do as a want, becomes an errand, and its live message appears |
| `change_errand` | a want added, changed or dropped; its checks, its notes |
| `stop_errand` | everything it has underway is dropped |
| `watch_errand` | from now on it is looked for every day |
| `list_errands` | the person's errands, open and ended, a line each |
| `read_errand` | one errand whole: its goal, each want with its sources, its candidates with why each was or wasn't picked, its picks |
| `read_candidate` | all there is of one thing on offer, with its report |
| `show_candidates` | the things named, as a message like the picks |
| `read_market` | what such things are offered for |
| `list_sources` | who can be asked, and what they cover |

**What it is given unasked** is what a person would have in mind: the chat's latest lines, each that replies to
something naming it; the errands open now, a line each; and the picks sent lately. An errand that has ended is not
there. It is one call away, and the agent calls when the person's words point to it. Today's searches all stand in
every turn, under an instruction to bring up old ones: that is what kept the BMW alive, and both go.

**What it isn't given** is the work itself: it sees that an errand runs, not each find, and never waits for one.

An errand runs once. 🔔 under the picks, or the agent when asked, makes it **watched**: a schedule at the broker, every
day, for each want. It then speaks only when something new would make the five, and says what it would replace.

## 5. What the person sees

| When | What |
|---|---|
| under 1 s | 👀 on their message: it is read |
| as the agent starts an errand | its live message: what was understood, what will be checked, a **Stop** button |
| as it happens | its lines tick off, redrawn at most once in 2 s for a chat, always as things stand now |
| 60 to 90 s | the picks, as a new message, so the phone tells of it. The live message shrinks to one line |

These are aims, to be measured from the first day: each fact and step logs its errand and how long it took.

The live message is an ordinary message that is edited. Telegram's own live drafts look better, but as its docs read,
a draft goes when the bot sends a message, so one errand's answer would wipe another's progress.

With several wants, each has a line of its own with its count: "Yoyo 2: 14 found", "Yoyo 3: looking".

A line is ticked by what the errand knows and by nothing else, so the message can't say "done" of something that
isn't. After a restart it is drawn again from the same knowledge.

**The picks** are one message: the advice in a line ("I'd take 1. Take 2 if the round shape is refused"), then each
pick with its photo, its price beside what such things cost, its checks and what people say, with **Open**, ✅ and ❌.
Below, folded, why the others weren't chosen. Fewer than five come when fewer deserve it.

**A check** is *shown* by a report or an official list, *claimed* by the seller alone, or *unknown*. A safety check
needs to be shown: claimed or unknown keeps a thing out of the picks, and the answer says how many that left out.

## 6. The broker: one new write

A finder that said yes couldn't say that it had looked, so "search complete" could only be guessed from silence. Now it
can ([order-broker.md](../../docs/order-broker.md), §4.3):

`POST /orders/{id}/looked`, by a finder that answered yes: it has looked through all its place has now. The offer
keeps `looked_at`, and the log gets `offer.looked`. Saying it again changes nothing. The finder may deliver more later,
as when an order is watched. One that never says it is waited for until the errand's own deadline.

Nothing else changes: the broker still reads no content.

## 7. Reports: the broker as a hub of information

A third kind of answer, beside `items` and `market` ([order-content.md](../../docs/order-content.md)): `"report"`.

```json
{
  "answer": "report",
  "want": "Nissan Patrol Super Safari 2022",
  "extra": { "questions": ["What do owners complain about?", "Which driver assistance does it have?"] }
}
```

The finding holds `report.txt`, role `report`: for each question what was found, in words, a line for each claim with
who says it, when and where. "Nothing found" is an answer too. Its full shape is a page of its own, beside
[market-orders.md](../../docs/market-orders.md), written before the first finder that tells one.

The first such finder is `web`: it searches the open web and reads what it finds. Others follow without a change to
the shopper: buyers' reviews on Amazon and noon, lists of recalled products, owners' forums.

## 8. Finders: the same division

Each of the five finders had its own copy of the loop that follows orders, 1,327 lines in all, and each did one
thing at a time. The loop now lives in `libs/finder`, and a finder is left with what only it knows:

```rust
// reads an order: yes with a query, or no with a reason
trait Judge<Q> { async fn judge(&self, order: &Order) -> Result<Answer<Q>, JudgeError>; }

// looks through all its place has for an order now, gives the courier each thing as it is found, and says when to
// look again. What it remembers of the order until then, it keeps in `seen`
trait Look<Q, S> {
    async fn look(&self, order: &OpenOrder<Q>, seen: &mut S, courier: &mut Courier<'_>)
    -> Result<Again, LookError>;
}
```

The library answers offers side by side, gives each open order a look of its own, drops the look when its order ends,
says `looked` after it, and looks again on the finder's own cadence ([README](../../libs/finder/README.md)). The site is
still asked politely, one request at a time: orders take turns at it, request by request, where one order used to keep it
until it was through.

Telegram's mirror and CarSwitch's index are kept beside this as they are; a look reads them.

## 9. Where things go

```
seekers/shopper/
  domain/    errand, goal, facts, needs, candidates, picks, progress: pure
  actions/   take_fact, claim_step, finish_step; workers/, one file for each kind of step
  agent/     what the agent is told, and its tools
  models/    sift, compare: each with its instructions and how its answer is read
  store/     SQLite: one repository per table, and the batch that commits them together
  chat/      Telegram: what it hears as facts, how picks and progress are drawn
  app/       config, the listeners, how many workers of each kind, the painter
```

| To add | Touch |
|---|---|
| a shop, a forum, a recall list | a new finder. The shopper offers it as soon as it registers |
| a kind of answer | its page in `docs/`, and what the errand asks for |
| a step | its kind: the build then fails until its need, its progress line and its worker are there |
| another look for the picks | `chat/` |
| another messenger | a crate beside `chat/` |
| more work at once | a number in `shopper.toml` |

**To see what is going on**, the steps' table answers it: what is underway, for which errand, for how long, and what
failed and why. Each log line carries its errand, so one errand reads from start to end.

**To test it**, the errand is handed facts in order and asked what it needs, with no fakes at all: two errands whose
facts are mixed, a goal changed halfway, a source that never finishes.

## 10. Simpler shapes, and why not

- **A task in memory for each search**, running from "ask" to "answer" like a script. The least code. But a restart
  loses it, a change halfway has to be threaded through every wait, and nobody can see where it stands.
- **Today's loops, several of each.** It removes the queue and keeps what causes it: one judge that reads everything
  without knowing whose it is or when it is enough.
- **A workflow engine.** It would do this well, and be another server to run for a bot that serves a few people.

## 11. In this order

Each is of use by itself.

1. **Side by side in the finders**: `looked` at the broker, and the loop in `libs/finder`. *Built.*
2. **Errands**: facts, needs and steps; the agent's tools; the live message; five picks; stop that stops. The old
   searches end at the switch, and the chat stays.
3. **Reports**: the order, the `web` finder, checks shown by sources.
4. **Markets**, as already designed.
5. **Watching**: 🔔.

## 12. Decided

- Sifting is Haiku 5.5's, for speed. The agent and the comparison stay with Sonnet 5.5.
- An errand has one want or several, and each want is asked for in orders of its own. The answer is one.
- The chat stays one. Telegram's topics aren't used: the agent is what tells topics apart.
