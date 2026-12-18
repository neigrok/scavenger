# Shopper: what comes next

A proposal. What runs today is in [README.md](README.md), and its words and shape are used here; each part of this
moves there as it is built.

Errands run side by side, end in at most five picks, know what others say of such things, and what such things cost.
What they can't do yet is know what is said of the very thing found.

---

## 1. One more step

| Step | Needed when | Brings |
|---|---|---|
| **inquire** | the sift is done | orders: a report on each kind of thing left that nobody asked about |

Today a report is on what the person named, or on the kind of thing when they named nothing, since it is asked for
before anything is found. So for "a baby pacifier" the tests tell which to look for, but nobody looks up the very one
picked. **Inquire** does, for the two or three models the sift leaves. It costs 18 s more, so it is for what was named by
its kind alone, and it waits until the rest is quicker (§3).

With several wants, each has its own price, so the choice between them is part of the advice: "The Yoyo 3 is 600 AED
dearer, and what it adds is the newborn set. If you have one, take the Yoyo 2."

## 2. Simpler shapes, and why not

- **A task in memory for each errand**, running from "ask" to "answer" like a script. The least code. But a restart
  loses it, a change halfway has to be threaded through every wait, and nobody can see where it stands.
- **A workflow engine.** It would do this well, and be another server to run for a bot that serves a few people.

## 3. In this order

Each is of use by itself, and each waits for its own go-ahead.

1. **Side by side in the counterparties**: `looked` at the broker, and the loop in `libs/counterparty`. *Built.*
2. **Errands**: facts, needs and steps; the agent's tools; the live message; five picks; a stop that stops. *Built.*
3. **Reports**: the order, the `openweb` counterparty, warnings and checks shown by sources. *Built.*
4. **Sooner**: pages read side by side on Dubizzle, Amazon and noon, at one pace for each site. *Built.*
5. **Watching**: 🔔, an errand that goes on looking for a month and speaks only of what makes its picks. *Built.*
6. **Markets**: a segment beside each want, its market read beside the search and kept a week for everyone, picks
   priced against like things, and `read_market` and `read_listing` for the agent. *Built.*
7. **Research**: an errand with a brief finds out in rounds, over the broker, what to look for, and its picks say why
   these. *Built.*
8. **Missing sources**: the agent and research say which counterparty they lacked, so the next one built is the one missed.
9. **More to read**: the web counterparty reads whole pages; then shop reviews, authorities, Reddit, Telegram talk and
   YouTube reviews by their transcripts.
10. **Inquire**: a report on the very models left.
