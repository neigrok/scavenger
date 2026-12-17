# Shopper: what comes next

A proposal. What runs today is in [README.md](README.md), and its words and shape are used here; each part of this
moves there as it is built.

Errands run side by side and end in at most five picks. What they can't do yet is know more than the sellers say: what
owners complain of, whether a product was recalled, what such things cost. And each looks only once.

---

## 1. Two more steps

| Step | Needed when | Brings |
|---|---|---|
| **ask** | a want's revision wasn't asked for yet | its orders: things, their market, a report on their kind |
| **inquire** | the sift is done | orders: a report on each thing sifted |
| **compare** | the reports and the market are in, or 30 s passed | the picks |

With several wants, each has its own price and its own complaints, so the choice between them is part of the advice:
"The Yoyo 3 is 600 AED dearer, and what it adds is the newborn set. If you have one, take the Yoyo 2."

## 2. Reports: the broker as a hub of information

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

**A check is then *shown*** by a report or an official list, where today it is at best *claimed* by the seller. A
safety check needs to be shown: claimed or unknown keeps a thing out of the picks, and the answer says how many that
left out.

**A question is an errand too.** "What do people say about this car?" takes looking up, so it has a live message, and
its answer is a report in the agent's words. And before anyone asks, an errand inquires about what its checks need.

## 3. The market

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

## 4. Watching

An errand runs once. 🔔 under the picks, or the agent when asked (`watch_errand`), makes it **watched**: a schedule at
the broker, every day, for each want. It then speaks only when something new would make the five, and says what it
would replace.

## 5. Sooner

Picks take 55 to 75 s, and 40 s of it is waiting for the slowest place. A finder reads its detail pages one after
another, about two seconds each: read side by side, a few at a time, they would be there in a third of it.

## 6. Simpler shapes, and why not

- **A task in memory for each errand**, running from "ask" to "answer" like a script. The least code. But a restart
  loses it, a change halfway has to be threaded through every wait, and nobody can see where it stands.
- **A workflow engine.** It would do this well, and be another server to run for a bot that serves a few people.

## 7. In this order

Each is of use by itself, and each waits for its own go-ahead.

1. **Side by side in the finders**: `looked` at the broker, and the loop in `libs/finder`. *Built.*
2. **Errands**: facts, needs and steps; the agent's tools; the live message; five picks; a stop that stops. *Built.*
3. **Reports**: the order, the `web` finder, checks shown by sources.
4. **Markets.**
5. **Watching**: 🔔.
