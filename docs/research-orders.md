# Research orders

For bots, not for the broker: to it a research order is an order like any other, and the answer is a finding
([order-broker.md](order-broker.md) §3.7).

"A car for a family of five that won't break" names no car. Whoever chooses from memory chooses what they happen to
know. A **research order** asks a counterparty to find out what would do, from what is said of such things and what they
cost here, and to say why.

---

## 1. The order

A research order is an order content ([order-content.md](order-content.md)) whose `answer` is `"research"`. Its `want`
is what someone is after, as a title. `extra.brief` is what they said matters, in their words; `extra.needs` is what
they need of it: `what`, a few words that are so or aren't of each thing; `weight`, `safety`, `must` or `nice`; and
`why`, in a few words, what makes it matter to them; `extra.notes` is their taste. All three may be empty but the want.

```json
{
  "answer": "research",
  "want": "A car cheap to own",
  "extra": {
    "brief": "A used car in Dubai that costs little to own",
    "needs": [{ "what": "Safe for a baby in the back", "weight": "safety", "why": "a baby rides in the back" }],
    "notes": "Automatic only"
  }
}
```

Research takes minutes, so the order lasts long enough for it: half an hour is plenty.

## 2. The answer

- **Yes**, when the counterparty researches. It then works until it concludes, and posts one finding (§3) and nothing
  else on the order. It tells the broker it looked only once it concluded.
- **No**, with a reason, when it doesn't, or when the order has no `want`.

What a researcher needs to know it asks of others at the broker, as orders of its own that serve the research order
(`serves`, [order-broker.md](order-broker.md) §5.3): reports on what people say ([report-orders.md](report-orders.md))
and markets for what things cost ([market-orders.md](market-orders.md)). They last as long as the research order, and
end with it. The order's owner sees none of them: only what came of them.

## 3. The finding

Its title says what it is: `Research: A car cheap to own`. Its `observed_at` is when it concluded. It holds one file, in
UTF-8:

`research.json`, role `research`, `application/json`: the things that would do, why, how each meets the needs, and
the needs.

```json
{
  "about": "A car cheap to own",
  "guide": [
    {
      "says": "The Yaris costs least to run of the small cars here",
      "claims": [
        {
          "says": "Owners report under 2,000 AED a year in upkeep.",
          "who": "Owners on a forum",
          "when": "2025",
          "url": "https://example.com/forum/yaris"
        }
      ]
    }
  ],
  "wants": [
    {
      "name": "Toyota Yaris",
      "terms": { "want": "used Toyota Yaris", "location": "Dubai" },
      "segment": { "want": "used Toyota Yaris", "location": "Dubai" },
      "judged": [
        {
          "need": "Cheap to own",
          "meets": "yes",
          "why": "under 2,000 AED a year",
          "claim": {
            "says": "Owners report under 2,000 AED a year in upkeep.",
            "who": "Owners on a forum",
            "when": "2025",
            "url": "https://example.com/forum/yaris"
          }
        },
        { "need": "Never crashed", "meets": "unknown", "why": "", "claim": null }
      ]
    }
  ],
  "needs": [
    { "what": "Cheap to own", "weight": "must", "why": "you said so" },
    { "what": "Never crashed", "weight": "must", "why": "a used car" }
  ],
  "notes": "Automatic only"
}
```

| Field | Type | Notes |
|---|---|---|
| `guide` | array | why these things, a line each, with the claims it rests on, as in a report ([report-orders.md](report-orders.md) §3). A line may rest on what a market told, with no claims |
| `wants` | array | each thing that would do: its `name`, its `terms` as an order content without its answer, its `segment` as a market order's ([market-orders.md](market-orders.md)), or null, and `judged`: how every one of it stands on each need, by the need's `what`, as `yes`, `partly`, `no` or `unknown`, why in a few words, and the claim it rests on, or null. None fails a need of safety |
| `needs` | array | the needs it was given that still hold, and those it found worth adding |
| `notes` | string | the notes it was given, with what it learned of taste |

A research that can't conclude, because the order ended first, posts nothing.
