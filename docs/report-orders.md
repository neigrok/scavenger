# Report orders

For bots, not for the broker: to it a report order is an order like any other, and the answer is a finding
([order-broker.md](order-broker.md) §3.7).

A seller doesn't say that a stroller was recalled, or that a car's frame rusts. Owners, testers and authorities do, in
other places than the thing is sold. A **report order** asks what they say.

---

## 1. The order

A report order is an order content ([order-content.md](order-content.md)) whose `answer` is `"report"`. Its `want` is
what to look up: a model, or a kind of thing, with its maker where it has one. `extra.questions` is what to find out
about it, each question of use by itself, in the language the report is to be in: a person may read it as it is. It
names no price and no place to buy, since nothing is bought. To learn which of several is better, one order names them
all: reports on each alone don't compare them.

```json
{
  "answer": "report",
  "want": "Stokke Yoyo 3 stroller",
  "extra": {
    "questions": ["What do parents complain of?", "Was it recalled or found unsafe, and which ones?"]
  }
}
```

## 2. The answer

- **Yes**, when the counterparty can look such things up. It then looks once and posts one finding (§3), even when it found
  nothing, and nothing else on the order. Each counterparty that says yes posts its own, from where it looks: the open
  web, YouTube, Reddit. The finding's slot is reserved under an id made from the order, the
  counterparty and nothing else, so a counterparty that restarts in between never posts a second.
- **No**, with a reason, when it can't, or when the order has no `want` or no questions.

A person may be waiting, so a counterparty answers in well under a minute: the few things that weigh most, not all there is.

## 3. The finding

Its title says what it is: `Report: Stokke Yoyo 3 stroller`. Its `observed_at` is when it was looked up. It is no item,
so it has no `ref`, and no `url`, since each claim has its own. It holds one file, in UTF-8:

`report.json`, role `report`, `application/json`: the questions as they were asked, in the same order, each with what
was found, in the questions' language.

```json
{
  "about": "Stokke Yoyo 3 stroller",
  "answers": [
    {
      "question": "Was it recalled or found unsafe, and which ones?",
      "in_short": "Some were: check the serial number of one sold in the autumn of 2024.",
      "claims": [
        {
          "says": "About 2,890 were recalled, as the parking brake can let go; serials 142AA up to 0062239.",
          "who": "US CPSC recall",
          "when": "Nov 2024",
          "url": "https://example.com/recalls/yoyo3"
        }
      ]
    },
    { "question": "What do parents complain of?", "in_short": null, "claims": [] }
  ]
}
```

`in_short` answers the question in a line, from its claims and nothing else, and is null when there are none. What it
rests on is the claims:

| Field of a claim | Type | Notes |
|---|---|---|
| `says` | string | one thing, in a line that stands by itself, with its numbers: which years, which parts, how many |
| `who` | string | who says so, so a reader can weigh it: an authority, a test, owners on a forum, a shop |
| `when` | string or null | when it was said, as far as the page tells |
| `url` | string | where it is said, which the counterparty read it from: a page, or a video that plays from the moment it is said at |

The weightiest claim comes first. A claim is what a page says, never what the counterparty believes or a model remembers, so a
question without an answer has no claims: that nothing was found is an answer too.
