# Market orders

For bots, not for the broker: to it a market order is an order like any other, and the answer is a finding
([order-broker.md](order-broker.md) §3.7).

Whether a price is low depends on what else is on offer, and why it is low is seldom a matter of price: the
cheapest Teslas mostly have a dead battery, or none. A finder sees a whole place at once, so it can tell both.
A **market order** asks it to.

---

## 1. The order

A market order is an order content ([order-content.md](order-content.md)) whose `answer` is `"market"`. Its
other fields describe a **segment**: what, where, which years. It asks what the things in the segment are
offered for: all of them, not those that would suit someone.

A segment has no price in it, since a price would cut off the market it asks about. A seeker leaves out
`budget` and any constraint on price, and a finder passes over either.

```json
{
  "answer": "market",
  "category": "cars",
  "want": "Tesla Model 3",
  "location": "Dubai",
  "constraints": [{ "key": "year", "op": "gte", "value": 2019 }]
}
```

## 2. The answer

- **Yes**, when the finder covers the place and the kind of thing, and tells markets. It then looks once and posts
  one finding (§3) that holds the segment's market as its place has it, even when that is nothing, and nothing
  else on the order. The finding's slot is reserved under an id made from the order and the finder's own name, and
  nothing else, so a finder that restarts in between never posts a second.
- **No**, with a reason, when it doesn't.

A seeker may hold its judging until the market has come, so a finder tells it as soon as it can: in minutes.

A finder that doesn't know `answer` takes a market order for any other, and posts a finding for each thing it
finds. So a seeker keeps a market order active for about an hour, and passes over its findings that have no file
with the role `market`.

## 3. The finding

Its title says what it is and how many: `Market: Tesla Model 3 in Dubai, 412 listings`. Its `observed_at` is when
the place was looked at, and its `url` the search's own address, if it has one. It is no item, so it has no `ref`.
It holds two files, in UTF-8.

### 3.1 `market.txt`, role `market`, `text/plain`

The market in words, for a model or a person to read: a header, an empty line, then a line for each listing,
cheapest first.

```
Tesla Model 3, 2019 or newer, in Dubai, on Dubizzle at 2026-12-16 06:04 UTC.
412 listings, 9 of them without a price. Below are the 100 cheapest and 200 spread evenly over the other 303;
103 are left out. Only the 100 cheapest were opened; the others show no more than the search lists.
Not checked: the year, which some listings don't say.

AED 21,000 · 1 · Tesla Model 3 · 2019 · 160,000 km · GCC specs · Battery dead, sold as is, buyer takes it away
AED 27,500 · 2 · Tesla Model 3 Standard Range · 2019 · Perfect inside and out · No battery. The car was bought for parts, doors and glass are original.
…
AED 96,000 · 187 · Tesla Model 3 Long Range · 2022 · 48,000 km · GCC specs
…
```

**The header** says, in the finder's own words:
- the segment as the finder read it, so a seeker sees what was looked for, and anything in the segment it couldn't
  check;
- the place, and when it was looked at; and how far back, when its offers never end, as a chat's posts:
  `posts since 2026-10-17`;
- how many listings it read; and when that isn't all the place has, how many there are and which it read, such as
  the newest;
- how many have no line for want of a price, and how many are left out.

**A line** is the price, the listing's number and a short description, with ` · ` between them:
- The price has its currency, and its period when it is a rent: `AED 95,000 a year`.
- The number counts the lines from 1. It names the listing in this finding alone.
- The description is the listing's title, then the fields that move a price (year, distance, condition, specs,
  size, area), then what the seller wrote, from its start, all on one line and cut at about 200 characters. A post
  without a title is its text. These are the place's own words: no model is asked to write a line, and nothing is
  judged.
- A post that offers several things has a line for each one in the segment.

Why a thing is cheap is mostly in what the seller wrote. Where the place's lists don't show that, a finder opens
at least the 100 cheapest listings to read it, and the header says when the others weren't opened: a short line is
then no sign of a sound thing.

**No line without a price.** A listing has none when it names no price, or one that is no price, such as 0 or 1, or
one in another currency or for another period than most. The header counts them.

**At most 300 lines.** With 300 priced listings or fewer, each has its line. With more, the 100 cheapest all have
theirs, because the low end is where the reasons differ most; 200 more are spread evenly over the others in the
order of their prices, the dearest among them. Where most things are offered, most lines are.

### 3.2 `listings.jsonl`, role `listings`, `application/jsonl`

What to open when a line isn't enough, and the prices for a program to read: one JSON object for each line of
the market, in the same order.

| Field | Type | Required | Notes |
|---|---|---|---|
| `number` | integer | yes | its number in `market.txt` |
| `price` | object | yes | `amount` and `currency`, as in an order's `budget` |
| `per` | string | for a rent | `month`, `year` … |
| `url` | string | no | where it is, when it has an address |
| `description` | string | yes | all the finder has of it in words, uncut: its title, its fields by name and what the seller wrote |

```json
{"number": 2, "price": {"amount": "27500.00", "currency": "AED"}, "url": "https://example.com/ad/456", "description": "Tesla Model 3 Standard Range\nYear: 2019\nBody condition: Perfect inside and out\n\nNo battery. The car was bought for parts, doors and glass are original."}
```

A market of nothing has a header that says so, and an empty `listings.jsonl`.
