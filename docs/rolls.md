# Rolls

For bots, not for the broker. A sibling of [offers.md](offers.md).

An owner who has a place looked through again and again wants to know what came there and what went. Findings alone don't
tell: a look cut short by its order's end leaves things out that are still on offer. So a counterparty that can say all
its place lists for an order posts a **roll**: one finding with the file `roll.json`, role `roll`.

```json
{ "whole": true, "refs": ["1017", "1022", "1038"] }
```

| Field | Type | Notes |
|---|---|---|
| `whole` | boolean | the place lists nothing for the order beside these, so a thing missing here is not on offer there |
| `refs` | list of texts | each thing listed that the order wants, by the `ref` its own finding carries |

- **Only an order of a schedule** gets one: its `series` is set. Nobody compares what a single look listed.
- **One for each order**, posted as soon as the lists are read and before the things themselves, whose pages may take
  longer to read than the order lasts.
- **Not whole** is said whenever something may be missing: a search the place pages no deeper into, or one not read to
  its end. When a list can't be read at all there is no roll until it can.
- **A counterparty that never knows all its place lists** posts none: one that takes the best twenty of a search, or
  reads the last days of a channel.

A thing can be missing from a whole roll and be back in the next, so an owner does well to wait for a second one before
taking it for gone.

`counterparty_domain::roll::Roll` is the roll, and `Courier::deliver_roll` posts it.
