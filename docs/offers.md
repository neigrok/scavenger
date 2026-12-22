# Offers

For bots, not for the broker. A sibling of [order-content.md](order-content.md).

A finding of a thing on offer carries, beside whatever its counterparty keeps of it, one file every owner reads the
same way: `offer.json`, role `offer`. An owner compares offers by it without reading a word of their ads.

```json
{
  "price": { "amount": "55900", "currency": "AED" },
  "attributes": {
    "kind": "Mazda CX-30",
    "trim": "Elite",
    "year": 2023,
    "km": 55630,
    "seller_type": "dealer",
    "curtain_airbags": true
  }
}
```

| Field | Type | Notes |
|---|---|---|
| `price` | object or null | `amount` (a decimal as a string) and `currency` (ISO 4217), as in an order's `budget`. Null when none is asked |
| `attributes` | object | what the counterparty can say of it: each name a number, a boolean or a short text |

**What isn't known isn't there.** An attribute left out says nothing either way. A page's list of what a thing has is told
as a boolean for each thing listed, always `true`: that it doesn't list curtain airbags doesn't say it has none.

**Names** are lower case with underscores. These mean the same from everyone who tells them:

| Name | Holds |
|---|---|
| `kind` | the make and the model, or what the thing is called without what sets this one apart: "Mazda CX-30" |
| `trim`, `year`, `body`, `fuel`, `transmission` | of a vehicle; `fuel` is `petrol`, `hybrid`, `diesel`, `electric` |
| `km`, `km_a_year` | how far it was driven, and that over its age, a year at least |
| `specs` | the market it was built for: `gcc`, `american` |
| `accidents` | `none`, `minor`, `serious`, as its seller or an inspector says |
| `seller_type` | `owner`, `dealer`, `shop` |
| `seller` | a business's name. A person who sells their own thing isn't named |
| `inspected`, `warranty`, `first_owner`, `export_only` | booleans |
| `service_history` | `agency`, `garage`, `none` |
| `condition`, `location`, `brand` | short texts |
| `posted_on`, `first_posted_on` | dates: when the ad was last put up, and when it first was |
| `rating`, `ratings` | stars out of five, and how many gave them |
| `rent_period` | what a rent's price is for: "a month", "a year" |

Anything else a page lists by name goes under that name, and a figure's unit joins it: `screen_size_inches`. `price`,
`fair_price`, `below_fair_percent`, `loss_a_year` and `cost_a_year` are an owner's to work out, never told here.

`libs/order-content` writes and reads the file: `offer::OfferSheet`.
