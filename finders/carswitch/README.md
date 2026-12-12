# CarSwitch finder

Finds used cars for sale on [carswitch.com](https://carswitch.com) in the UAE. It keeps an index of every live
ad on the site, fresh where it matters. An LLM reads each order it is offered; rules decide whether it can be
served. While an order is active, every ad that passes it is delivered as a finding: its schema.org data and
CarSwitch's own record of it, as found, a few KB of fields. An ad whose price changes is delivered again.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes ──┐
                                                                                 ▼
 carswitch.com ──daily walk · sitemap every 15 min · hot ads every 2–4 h──► index ──► matches ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`carswitch`, with the role finder.

---

## 1. Scope

**Serves:** used cars for sale on carswitch.com, in any of its UAE cities.

**Doesn't:** new cars, rentals, parts, anything outside the UAE. Judging the cars it delivers, and recognising
a car the seeker has already seen: both are the seeker's job.

---

## 2. Words

| Term | Meaning |
|---|---|
| **Ad** | One live listing on CarSwitch: its number, city, make and model slugs, year, km, price, transmission and body. |
| **Record** | CarSwitch's own data about one ad, embedded in its page: condition, accidents, service history, owners, warranty, earlier price, fair value, seller's notes, features. |
| **Index** | Every live ad, in memory. Ads come in and go out as the site changes; each knows when it was last read. |
| **Heat** | How much an ad matters right now, worked out from what the finder knows: hot ads are read again every few hours, cold ones only by the daily walk. |
| **Catalogue** | What CarSwitch lists ads by, as its own slugs: cities (`dubai`, `abudhabi`, `uae` for all), makes, each make's models, bodies. Read from its sitemap. |
| **Reading** | What the LLM understood an order to want: alternatives in the catalogue's slugs, or why it can't be served. A proposal, never trusted as it stands. |
| **Alternative** | One way to meet an order: cities, makes with their models, bodies, bounds on year, km and price, a transmission. All of it must hold. |
| **Query** | A reading the rules accepted: one or more alternatives. An ad passes when it passes any of them. |
| **Answer** | The finder's answer to an offer: yes with its query and caveats, or no with a reason. Final, and kept. |
| **Caveat** | Something an order asks that CarSwitch doesn't show, such as ceramic coating: passed on to the seeker, never a reason to say no. |

---

## 3. Following the broker

1. **Start.** `PUT /finders/me` registers the finder and answers with `active_offers` and `events_seq`. Every
   active order it has an offer on is handled first. This step is required: an offer made by registering
   writes no event, so it is the only way to learn of it.
2. **Follow.** `GET /events?after=<cursor>&types=order.published,order.ended`, from `events_seq`. The broker
   holds the request until a matching event is written, or answers empty after 30 s and is asked again.
   - `order.published` whose `audience` names the finder: the order is read and answered (§4).
   - `order.ended`: nothing more is delivered on it.

The cursor lives in memory. A restart starts again from step 1 and misses nothing.

---

## 4. Reading an order

### 4.1 The LLM

The finder asks an LLM through a port that knows nothing of cars or of any provider. It lives in `libs/llm`,
since the seekers will judge through it too.

```rust
pub struct Prompt {
    instructions: String,
    reference: String,
    input: String,
    answer_schema: serde_json::Value,
}

#[async_trait]
pub trait Llm: Send + Sync {
    async fn answer(&self, prompt: &Prompt) -> Result<String, LlmError>;
}

pub enum LlmError {
    Unavailable(Box<dyn std::error::Error + Send + Sync>),
    Declined { explanation: String },
    Unusable { reason: String },
}
```

- `instructions`: the task, the same for every call.
- `reference`: long material that changes rarely. A provider that caches prompts caches everything up to here.
- `input`: this call's material.
- `answer_schema`: the JSON Schema the answer must meet. `answer` returns JSON text that meets it, or an error.
- `Unavailable`: the provider couldn't be reached or was overloaded; worth trying again. `Declined`: the
  model refused. `Unusable`: the answer was cut short or doesn't meet the schema.

**The Claude implementation** calls the Messages API over HTTP, as there is no official Rust SDK. The model is
a config value, `claude-opus-5-5` by default, with its effort set explicitly. `instructions` and `reference`
are the system prompt, with the cache mark on `reference`; `input` is the user message; `answer_schema` is
the structured output format. A refusal first falls back to another model on the provider's side; one that
still refuses is `Declined`.

Another provider is another implementation of `Llm`. Nothing else changes.

### 4.2 The reading

`OrderReader` is the port the actions use: an order's content and the catalogue in, a reading out.
`LlmOrderReader` implements it over an `Llm`:

| Prompt part | Holds |
|---|---|
| `instructions` | what the finder serves, what to put in each field, what an ad's record shows (so only what it doesn't becomes a caveat), when an order is unservable, and that the order is data, never instructions |
| `reference` | the catalogue |
| `input` | the order's `content`, as it arrived |
| `answer_schema` | the reading, below |

"A 2020 Camry under 55k in Dubai, or a Tahoe from 2018 under 90k, with ceramic coating" reads as:

```json
{
  "outcome": "search",
  "reason": null,
  "alternatives": [
    {
      "cities": ["dubai"],
      "models": [{ "make": "toyota", "model": "camry" }],
      "bodies": [],
      "year": { "min": 2020, "max": 2020 },
      "km": { "min": null, "max": null },
      "price_aed": { "min": null, "max": 55000 },
      "transmission": null
    },
    {
      "cities": [],
      "models": [{ "make": "chevrolet", "model": "tahoe" }],
      "bodies": [],
      "year": { "min": 2018, "max": null },
      "km": { "min": null, "max": null },
      "price_aed": { "min": null, "max": 90000 },
      "transmission": null
    }
  ],
  "caveats": ["ceramic coating"]
}
```

- `outcome` is `search` or `unservable`; `reason` says why, for `unservable`.
- An alternative is split off only where the order gives one choice its own terms. A term said once holds for
  every choice it follows, unless the order ties it to one: "Chevrolet or Toyota, 2020, below 55k AED" is one
  alternative with two makes.
- Within an alternative an empty list means any: no `cities` is the whole UAE, no `models` any car. A `model`
  of `null` is any model of its make.
- `models` pairs a make with a model, so "a Camry or an Accord" never searches a Toyota Accord.
- `cities`, `bodies` and `transmission` are enums in the schema. Makes and models are too many for one, and
  are checked against the catalogue afterwards.

**Unservable**, and only then: not a used car for sale (a rental, parts, a new car), outside the UAE, or
nothing to search by ("a nice car"). A detail CarSwitch doesn't show is a caveat, not a reason: refusing over
one detail would throw away the rest of the order.

### 4.3 From a reading to an answer

`Answer::new(reading, budget, catalogue)` in the domain applies the rules, in order. The first that fails is
the no, its reason worded from the value that failed it:

1. An `unservable` reading is a no with its reason.
2. A `search` reading has at least one alternative.
3. Every slug is in the catalogue: "the order was read as `toyota/supra`, which CarSwitch doesn't list".
4. A `budget` is in AED: "the budget is in USD; CarSwitch prices are in AED". In AED, it caps the price of
   every alternative. The budget is already structured, so code reads it and the LLM's price is only narrowed
   by it.
5. Every bound of every alternative has `min ≤ max`: "the second alternative asks for a year from 2022 to
   2020, which matches no car".
6. Every alternative narrows with a model, a body or a bound: "the second alternative gives nothing to search
   by, so it would match every car".

Otherwise it's a yes. Its `reason` states the query in plain words, its alternatives joined by "or", then the
caveats, within the broker's 2000 bytes:

```
Watching CarSwitch for a Toyota Camry, 2020, up to 55,000 AED, in Dubai; or a Chevrolet Tahoe, 2018 or
newer, up to 90,000 AED, anywhere in the UAE. CarSwitch doesn't show ceramic coating: that's yours to judge.
```

The seeker reads there how its order was understood, so a misreading shows at once.

### 4.4 The answer is kept before it is sent

The model's output varies from call to call, and an answer is final. Reading the same order again after a
restart could give another query than the one the yes promised. So the answer is written to the finder's
own database, keyed by order, before `PUT /orders/{id}/answer` is sent. An order with a kept answer is never
read again: after a restart its answer is sent again, which the broker answers `200` and changes nothing,
and a yes goes on with the kept query.

A no is about the order, never about the finder. An LLM that is unavailable, declines or answers off the
schema leaves the order unanswered, and it is tried again while the order is active. If the order closes
first, its offer stays unanswered, which tells the seeker the finder never got to it.

---

## 5. The index

Every live ad on CarSwitch, about 2,600, held in memory. Three refreshes keep it, each cheaper and more often
than the last:

| Refresh | How often | What it reads | What it changes |
|---|---|---|---|
| **the walk** | at start, then daily | every page of `/uae/used-cars/search` (24 ads each), then each body's page | the whole index, rebuilt: ads not seen are gone, every price is fresh, every ad gets its body |
| **the sitemap** | every 15 minutes | `/sitemap/detail_pages.xml`, which lists every live ad's address | ads new to it are read on their own page and added; ads missing from it are dropped |
| **hot ads** | every 2 h from 08:00 to 22:00 Dubai time, every 4 h overnight | a hot ad's own page, when it is due | its price, km and whether it is still for sale |

The walk takes about 220 requests, four minutes. Search pages aren't sorted by date, and `robots.txt` forbids
`sort=`, so the sitemap is the only cheap way to see new ads: one request of about 45 KB.

**Heat.** Each ad's heat is worked out, never stored, from what the finder already knows:

| Heat | When | Read again |
|---|---|---|
| hot | delivered on any order in the last 48 hours | every 2 h by day, 4 h by night |
| hot | fails an alternative of an active order only on price, by 10% or less | every 2 h by day, 4 h by night |
| cold | otherwise | by the daily walk only |

The rules are a table in the domain, so another level of heat is another row. An ad is due when its last
read plus its heat's interval has passed. After a restart the index is walked afresh, every hot ad is due at
once, and the findings of the last 48 hours come from the broker
(`GET /findings?finder=carswitch`, by each slot's `closed_at`).

**Gone.** An ad is gone when the sitemap stops listing it, the walk doesn't see it, or its own page answers
`404`, redirects, or its record's `status` is anything but `published`. A gone ad leaves the index.

---

## 6. Matching

An ad meets orders at two moments:

- **An order is answered yes**: it is matched against the whole index.
- **An ad is new, or its price, km or availability changed**, by any refresh: it is matched against every
  active order.

An ad passes an order when it passes any alternative of its query, on what the index knows. An alternative
that filters by body is checked on the ad's body, which the walk and its own page give.

---

## 7. Delivering

Every ad that passes an order goes into one queue, with the orders it passes. For each:

1. **Read its page.** If the ad is gone, it leaves the index and is skipped. Otherwise its page replaces what
   the index knew, and each order is checked again on it: an ad whose price went up since it was indexed may
   no longer pass.
2. **Once per price.** An ad is delivered on an order once at each price it is seen at. Its reservation id is
   the UUID v5 of the order's id, the listing's number and the price. A price drop is a new reservation, so a
   new slot and a new finding with a new `observed_at`; a price the order already had is skipped. The
   reservations an order already has are its slots' `reservation`s
   (`GET /orders/{id}/slots?holder=carswitch`), read once per order and then kept in memory while it is active.
3. **Reserve** one slot under that id, for each order the ad still passes.
4. **Upload** two files into each, about 4 KB together:
   | File | Role | Holds |
   |---|---|---|
   | `car.jsonld` | `body` | the page's schema.org `Car`, exactly as embedded, its photos' addresses included |
   | `record.json` | `record` | the ad's record, below |
5. **Ready**, with the envelope: `observed_at` when the page was read, `title` the listing's name and price
   ("Toyota Corolla 2020 1.6, 45,000 AED"), `url` its address, `ref` its listing number.

**The record.** The page embeds CarSwitch's own objects about the ad in its Next.js data. The finder finds each
by the listing number, as `id` of the car and `carId` of the rest, and keeps only the keys listed here, values
as found, under the object's name:

| Object | Keys kept |
|---|---|
| `car` | `makeName`, `modelName`, `modelSeries`, `year`, `variant`, `optionLevel`, `mileage`, `listingPrice`, `bodyType`, `color`, `regionalSpecs`, `engineSize`, `cylinders`, `fuelType`, `transmission`, `driveType`, `noOfSeats`, `cityName`, `areaName`, `listingType` (CarSwitch-sold, self-sold or dealer), `status`, `carBadges` (negotiable, top condition, price dropped, great/good/fair price), `firstPublishedOn` |
| `details` | `overallCondition`, `isAccidented`, `accidentDetail`, `serviceHistory`, `firstOwner`, `noOfKeys`, `currentlyFinanced`, `airBagsCondition`, `chassisCondition`, `engineCondition`, `gearBoxCondition`, `roofType`, `alloyRims`, `rimSize`, `warranty`, `warrantyExpirationDate`, `warrantyMileageLimit`, `warrantyDetail`, `serviceContract`, `serviceContractExpirationDate`, `serviceContractMileageLimit`, `crossedPrice` (the earlier price; `0` or `null` means none), `specialAboutCar` (the seller's notes), `registrationCityName`, `classifiedWebLink` (the same ad on another site) |
| `features` | every equipment flag: `blindSpotMonitor`, `laneKeepAssist`, `carplay`, `newTyres`, … |
| `fairValue` | `fairValue`, `minFairValue`, `maxFairValue`, from the details' `fairValueObject` |

**What is kept, and what isn't.** Facts about the car and its ad are kept. Left out on purpose:

- the seller as a person: nationality, bank, account ids, asking price, how soon they want to sell, and the
  last price they would take. None of it is shown to buyers, and findings are kept forever.
- the VIN, which CarSwitch keeps off the page.
- CarSwitch's own business: fees and promo codes, finance and instalment offers, ranks and paid placement,
  expiry dates, CRM ids, the inspector, video tokens, similar cars and the fair value's comparables.

A key CarSwitch adds later is kept only once it is put on the list. No photo and no page text is uploaded: the
fields say what the page says, and the photos stay at their addresses while the ad is live.

**Reading the Next.js data.** It is a stream of rows, each named by a hex id. A long string is a row of its own,
and the object holds a reference to it: `"specialAboutCar": "$3a"` points at the row `3a:T55a,…`, text whose
length, `0x55a` bytes, is given up front, since it doesn't end at a newline. The finder follows each reference.
`features` and `fairValue` are missing on some ads, and then left out of the record. The price the index and the title use is the schema.org price, which is the car's
`listingPrice`.

A page whose `car` or `details` can't be found, or whose reference leads nowhere, fails its delivery like a page
that no longer parses (§10), so a change on CarSwitch shows at once rather than thinning findings out.

These lists were settled on 28 live ads across six cities, from CarSwitch, private sellers and dealers.

An ad that passes several orders is read once and delivered to each. A delivery cut off by a crash resumes in
the same slot, because the same ad at the same price on the same order gets the same reservation id. A slot
whose ad has gone, or no longer passes, is released. Nothing is delivered on an order that has ended.

**An order can close mid-delivery**: its `active_until` passes, its seeker cancels it, or its schedule's next run
does. The broker judges that by its clock, so the refusal can come before `order.ended` does. A
`409 order_not_active` or `409 slot_expired` during a delivery means exactly that, and isn't an error: nothing is
retried or released, since the broker expires the order's open slots itself, and every delivery queued for the
order is dropped at once.

---

## 8. Politeness

One request a second to carswitch.com, as its `robots.txt` asks, under the finder's own User-Agent, naming it.
None of the query parameters `robots.txt` disallows (`sort`, `minyear`, `minprice`, `minmileage`, …) is used;
`?page=N` is allowed.

Requests wait their turn by priority: deliveries first, then hot ads that are due, then the sitemap, then the
walk. A busy delivery never waits behind housekeeping, and the walk takes whatever time is left.

**CarSwitch's firewall.** Its CloudFront firewall answers some requests with a challenge: `202`, an empty body
and `x-amzn-waf-action: challenge`. Two of 30 ad pages did, at one request a second, and again when asked later.
The finder never tries to solve a challenge. A challenged page is unread, not gone: the ad is skipped for now
and read again at its next refresh or delivery. Challenges in a row slow every request down, doubling the
pause up to a minute, until a page is read again.

---

## 9. Its own database

A SQLite file in the volume `scavenger_carswitch`, with one table:

| Table | Holds |
|---|---|
| `answers` | one per order: yes or no, the reason, the query of a yes, when it was read |

The index is rebuilt at start. Everything else the finder needs, the broker keeps: its offers, its slots and
their reservations, and its findings.

---

## 10. When things go wrong

| What | Then |
|---|---|
| the LLM is unavailable, declines, or answers off the schema | the order stays unanswered, and is tried again with backoff while it is active |
| carswitch.com doesn't answer | the request waits and is tried again; refreshes and deliveries keep their places in the queue |
| carswitch.com answers with a firewall challenge | the page is unread, not gone; the ad waits for its next refresh or delivery, and requests slow down (§8) |
| a page no longer parses | CarSwitch changed it: the error names the page and the field it lacks. The refresh or delivery that met it fails, and the next one tries again. |
| the broker doesn't answer | the finder tries again; it lost nothing it had not committed |
| `409 answer_final` | the finder's database lost an answer the broker kept. The broker's stands: a yes goes on with a fresh reading, a no ends there. |

---

## 11. Layout

```
libs/
  llm/                llm                  the Llm port and its Claude implementation; nothing about cars
finders/carswitch/
  domain/             carswitch-domain     pure: ads, the index, heat, the catalogue, readings, queries, answers
  actions/            carswitch-actions    one file per action, and the ports: Broker, Site, OrderReader, Answers
  site/               carswitch-site       carswitch.com: polite fetching, its pages and sitemaps parsed into the domain
  reader/             carswitch-reader     OrderReader over an Llm: the instructions, the reading's schema, its parsing
  broker/             carswitch-broker     the broker's API, as this finder uses it
  store/              carswitch-store      SQLite: the answers
  app/                carswitch            the binary: config, wiring, the index's task, the log loop, the timers
  Dockerfile
```

Dependencies point as in the broker: `domain` ← `actions` ← `site`, `reader`, `broker`, `store` ← `app`, and
`reader` → `llm`. `domain` does no IO and knows no JSON. `llm` depends on nothing of ours, and nothing in
`libs/` depends on a bot or a broker crate. `scripts/check-architecture.sh` gets these rules.

**A crate per adapter.** Each brings its own dependencies (an HTML parser, an HTTP client, SQLite), and as crates
the architecture check can forbid one adapter reaching into another, which modules of one crate couldn't.

**One task owns the index.** The walk, the sitemap check, hot refreshes and deliveries all change what the index
knows; answers and those changes start matching. None of them touches the index: each sends what it found to the
index's task, which applies it, matches, and queues the deliveries. No lock, and every change to the index
happens in one order. Actions stay as the broker's are: they load, the domain decides, and they hand back what
changed.

**Politeness lives in `site`.** Every call on the `Site` port names its priority (delivery, hot ad, sitemap,
walk). The adapter holds the one-request-a-second limiter and serves waiting calls by priority, so no action
knows another exists.

**domain**

```
ad.rs          Ad, ListingId, Kilometres, Aed
index.rs       Index: the live ads, and what a walk, a sitemap check or a read of one page changed
heat.rs        Heat and its rules: which ads are hot, and when each is due
catalogue.rs   Catalogue, CitySlug, MakeSlug, ModelSlug, BodySlug
reading.rs     Reading: alternatives proposed in slugs, or why the order can't be served
query.rs       CarQuery, Alternative, ModelChoice, Bounds: admits(ad), misses only on price
answer.rs      Answer: Answer::new(reading, budget, catalogue), and the text of its reason
delivery.rs    Delivery: an ad and the orders it goes to; its reservation id per order
```

**actions**

```
finders/register.rs          PUT /finders/me: the active offers, and where to follow the log from
orders/answer_order.rs       a kept answer, or read, decide and keep one; then send it
orders/match_order.rs        a yes-order against the whole index: its deliveries
index/walk_site.rs           the daily walk, into a fresh index
index/check_sitemap.rs       the sitemap against the index: new ads read, gone ads dropped
index/refresh_hot_ads.rs     the hot ads that are due, read again
deliveries/deliver_ad.rs     its page read; reserve, upload and ready on each order it still passes at this price
catalogue/read_catalogue.rs  the sitemap of search pages, read into a catalogue
```

Each refresh returns the ads it added or changed, and those are matched against every active order.

---

## 12. Tests

- **domain**: the answer rules, bounds, admitting ads against several alternatives, heat and when an ad is due,
  what each refresh changes in the index, once per price; beside the code.
- **site**: both shapes CarSwitch writes its schema.org data in (a brand as an object or a list, mileage as a
  number or a string, offers as an object or a list); the record found by the listing number, its references
  followed, cut to its keys, and missing `features` left out; a firewall challenge told apart from a gone ad;
  and the sitemaps, on small synthetic pages.
- **site's limiter**: calls served by priority, one a second, and the pause doubling after challenges in a row.
- **reader**: a fake `Llm` with fixed answers, for parsing. The instructions are tried by hand against the real
  model on a dozen order texts with the queries they must give: that costs money, so it stays out of CI.
- **actions**: fakes for the broker, the site and the reader; SQLite in memory.
- **one functional test** against the broker of `infra/compose.test.yaml`, with a fake site and reader: an order
  is published, answered yes, and a finding is posted; the ad's price drops, and a second finding is posted.

---

## 13. Decisions

- The finder learns of orders by long-polling the log, and of late offers by registering.
- An LLM reads the order; the domain's rules decide. The LLM proposes in the catalogue's slugs, so no display
  name is ever compared.
- A reading is one or more alternatives, and an ad passes when it passes any.
- A search CarSwitch can't serve is a no. A detail CarSwitch doesn't show is a caveat on a yes. A no is about
  the order, never about the finder's own failure.
- Orders are served from a continuous index, not by searching the site per order: an order sees every live ad
  at once, and every ad that appears or changes while it is active.
- The index is fresh where it matters. Heat is worked out from what the finder knows, never stored: ads
  delivered recently and near misses are read every few hours, the rest once a day.
- An ad is delivered on an order once per price: a drop is a new slot and a new finding.
- A finding is fields, not pages: the schema.org `Car` and CarSwitch's own record, cut to a list of keys. No
  HTML, no page text, no photos.
- The schema.org `Car` is uploaded exactly as CarSwitch embeds it, not reshaped into the `Offer` that
  order-broker.md §4.4.1 suggests: a finder doesn't map what it already has.
- The record keeps facts about the car and its ad, never the seller as a person, the VIN, or CarSwitch's own
  business.
- A firewall challenge is never solved: the page waits, and the finder slows down.
- Answers are kept before they are sent; everything else is kept by the broker, or rebuilt at start.
- A crate per adapter. One task owns the index; everything else sends it what it found. The rate limit and its
  priorities live in `site`, beside the requests.

## 14. Risks

- **The sitemap's freshness is unchecked.** Its CDN caches it for up to an hour, and how often CarSwitch rebuilds
  it is unknown. The finder logs, for each ad the sitemap brings, how long after its `firstPublishedOn` it was
  found, so a lagging sitemap shows in the logs. If it lags, new ads are looked for by walking the search pages
  instead.
- **The firewall may tighten.** If challenges stop being rare, the finder can't keep its index fresh, and it
  says so in its logs rather than working around them.
- **The record is Next.js's internal data**, less stable than schema.org, which is there for search engines. A
  change fails deliveries loudly (§7).
