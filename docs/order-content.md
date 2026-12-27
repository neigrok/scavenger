# Order content

For bots, not for the broker.

The broker never reads an order's `content` ([order-broker.md](order-broker.md) §3.7): it checks only
that it is a JSON object. This page is what owners and counterparties agree to put in it, so a counterparty can tell
what is wanted. A counterparty that can't make sense of an order answers no, with a reason.

| Field | Type | Notes |
|---|---|---|
| `category` | string | free form: `"cars"`, `"furniture/sofa"`, `"baby stroller"`; 120 characters at most |
| `want` | string | what is wanted, in a few words, as a seller would list it; the place, the money and the rest go in the fields below; 120 characters at most |
| `location` | string | where, in plain words; 120 characters at most |
| `budget` | object | the most the owner would pay for the item: `amount` (a decimal as a string, e.g. `"55000.00"`) and `currency` (ISO 4217, e.g. `"AED"`) |
| `constraints` | list of constraint | |
| `answer` | string | what to answer with: `"items"`, a finding for each thing that fits; `"market"`, what such things are offered for ([market-orders.md](market-orders.md)); `"report"`, what is known of them ([report-orders.md](report-orders.md)); or `"research"`, which things would do for what matters to someone ([research-orders.md](research-orders.md)). Without it, items. A counterparty answers no to a kind it doesn't bring, one it has never heard of included |
| `extra` | object | anything else |

All fields are optional; `want` is the one every counterparty reads first.

**An order asks for one thing.** For someone who would take either of two, a Yoyo 2 or a Yoyo 3, an owner publishes two
orders. Each is searched for and answered on its own, at its own price, and the owner puts what they bring together.

A **constraint** is an object with `key` (free form, e.g. `"price"`), `op` (one of `eq`, `in`, `gte`, `lte`,
`between`, `contains`, `near`), `value` (any JSON) and `hard` (boolean, default `true`). A hard constraint
rules an item out; a soft one is a preference.

```json
{
  "category": "cars",
  "want": "Toyota Camry",
  "location": "Dubai",
  "budget": { "amount": "55000.00", "currency": "AED" },
  "constraints": [
    { "key": "year", "op": "eq", "value": 2020 },
    { "key": "km", "op": "lte", "value": 100000, "hard": false }
  ]
}
```

A finding of a thing on offer tells it in typed values, in a file of its own: see [offers.md](offers.md).
All a place lists for an order asked again and again is told in another: see [rolls.md](rolls.md).
