# Shopper: what comes next

A proposal. What runs today is in [README.md](README.md), and its words and shape are used here; each part of this
moves there as it is built.

Errands run side by side, end in at most five picks, and know what others say of such things. What they can't do yet is
know what such things cost, or what is said of one very thing found. And each looks only once.

---

## 1. Two more steps

| Step | Needed when | Brings |
|---|---|---|
| **ask** | a want's revision wasn't asked for yet | its orders: things, and now their market too |
| **inquire** | the sift is done | orders: a report on each kind of thing left that nobody asked about |

Today a report is on what the person named, or on the kind of thing when they named nothing, since it is asked for
before anything is found. So for "a baby pacifier" the tests tell which to look for, but nobody looks up the very one
picked. **Inquire** does, for the two or three models the sift leaves. It costs 18 s more, so it is for what was named by
its kind alone, and it waits until the rest is quicker (§4).

With several wants, each has its own price, so the choice between them is part of the advice: "The Yoyo 3 is 600 AED
dearer, and what it adds is the newborn set. If you have one, take the Yoyo 2."

## 2. The market

"Cheap" means nothing without a market, and a price alone doesn't say why it is low. So the shopper asks the finders
for the market of what a person wants, with a market order ([market-orders.md](../../docs/market-orders.md)), and the
agent and the comparison read it as the finders wrote it: no averages, and no scale of conditions.

- **Segment**: what a market is asked for, as an order's content: what, where, which years, never a price. A want names
  the segment its thing belongs to.
- **Market**: what the things in a segment are offered for, as one finder tells it: a line per listing, cheapest first.

**The segment** is the agent's to write, beside a want's terms, or by itself when it only wants to know what something
costs. It is the market order's content without `answer`, which the shopper adds: the terms hold what one person would
take, the segment all such things, so it is wider than the terms and names no price. Segments with the same content,
compared as JSON by meaning, are one, whoever they were written for.

**Asking.** A segment is **due** when it was never asked for, when it was last asked for a week ago, or a day ago if no
finder told its market then. A due segment is asked for when an errand's want names it or the agent reads its market.

**Keeping.** A finding on a market order that has a file with the role `market` is the segment's market from that
finder, in place of an older one. The shopper keeps where the finding is, and reads its files from the broker.

**Reading.** The comparison has the lines of its wants' segments in front of it, so a price is read against things like
it: a running car against running cars, not against the whole segment. The agent moves through a market with two tools:

| Tool | Does |
|---|---|
| `read_market` | a segment's market: from each finder that told one its header, and its lines within a price range, a page at a time; how old each is, and whether a newer one was asked for |
| `read_listing` | one listing, by the finding `read_market` named and its number there: its price, its address and all the finder has of its description |

The agent then speaks of prices from the market, never from memory. The picks show each price beside what such things
cost.

## 3. Watching

An errand runs once. 🔔 under the picks, or the agent when asked (`watch_errand`), makes it **watched**: a schedule at
the broker, every day, for each want. It then speaks only when something new would make the five, and says what it
would replace.

## 4. Sooner

Picks take 55 to 75 s, and 40 s of it is waiting for the slowest place. A finder reads its detail pages one after
another, about two seconds each: read side by side, a few at a time, they would be there in a third of it.

## 5. Simpler shapes, and why not

- **A task in memory for each errand**, running from "ask" to "answer" like a script. The least code. But a restart
  loses it, a change halfway has to be threaded through every wait, and nobody can see where it stands.
- **A workflow engine.** It would do this well, and be another server to run for a bot that serves a few people.

## 6. In this order

Each is of use by itself, and each waits for its own go-ahead.

1. **Side by side in the finders**: `looked` at the broker, and the loop in `libs/finder`. *Built.*
2. **Errands**: facts, needs and steps; the agent's tools; the live message; five picks; a stop that stops. *Built.*
3. **Reports**: the order, the `openweb` finder, warnings and checks shown by sources. *Built.*
4. **Sooner**: pages read a few at a time in the finders.
5. **Markets.**
6. **Inquire**: a report on the very models left.
7. **Watching**: 🔔.
