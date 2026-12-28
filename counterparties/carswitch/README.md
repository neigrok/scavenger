# CarSwitch counterparty

Finds used cars for sale on [carswitch.com](https://carswitch.com) in the UAE. It keeps an index of every live
ad on the site, fresh where it matters. An LLM reads each order it is offered; rules decide whether it can be
served. While an order is active, every ad that passes it is delivered as a finding: its schema.org data and
CarSwitch's own record of it, as found, a few KB of fields. An ad whose price changes is delivered again.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes ──┐
                                                                                 ▼
 carswitch.com ──daily walk · latest every 5 min · hot ads every 2–4 h──► index ──► matches ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`carswitch`, and registers to take orders.

---

## 1. Scope

**Serves:** used cars for sale on carswitch.com, in any of its UAE cities.

**Doesn't:** new cars, rentals, parts, anything outside the UAE. Judging the cars it delivers, and recognising
a car the owner has already seen: both are the owner's job.

---

## 2. Words

| Term | Meaning |
|---|---|
| **Ad** | One live listing on CarSwitch: its number, city, make and model slugs, year, km, price, transmission and body. |
| **Record** | CarSwitch's own data about one ad, embedded in its page: condition, accidents, service history, owners, warranty, earlier price, fair value, seller's notes, features. |
| **Index** | Every live ad, in memory. Ads come in and go out as the site changes; each knows when it was last read. |
| **Heat** | How much an ad matters right now, worked out from what the counterparty knows: hot ads are read again every few hours, cold ones only by the daily walk. |
| **Catalogue** | What CarSwitch lists ads by, as its own slugs: cities (`dubai`, `abudhabi`, `uae` for all), makes, each make's models, bodies. Read from its sitemap and its filter. |
| **Reading** | What the LLM understood an order to want: alternatives in the catalogue's slugs, or why it can't be served. A proposal, never trusted as it stands. |
| **Alternative** | One way to meet an order: cities, makes with their models, bodies, bounds on year, km and price, a transmission. All of it must hold. |
| **Query** | A reading the rules accepted: one or more alternatives. An ad passes when it passes any of them. |
| **Answer** | The counterparty's answer to an offer: yes with its query and caveats, or no with a reason. Final, and kept. |
| **Caveat** | Something an order asks that CarSwitch doesn't show, such as ceramic coating: passed on to the owner, never a reason to say no. |

---

## 3. Following the broker

1. **Start.** `PUT /counterparties/me` registers the counterparty and answers with `active_offers` and `events_seq`. Every
   active order it has an offer on is handled first. This step is required: an offer made by registering
   writes no event, so it is the only way to learn of it.
2. **Follow.** `GET /events?after=<cursor>&types=order.published,order.ended`, from `events_seq`. The broker
   holds the request until a matching event is written, or answers empty after 30 s and is asked again.
   - `order.published` whose `audience` names the counterparty: the order is read and answered (§4).
   - `order.ended`: nothing more is delivered on it.

The cursor lives in memory. A restart starts again from step 1 and misses nothing. All of this is
`libs/counterparty`'s, shared by every counterparty: its `Follower` registers and follows, and when the broker answers
`cursor_unknown`, its log is no longer the one the cursor came from, so the counterparty registers again. Its `Desk`
answers each order (§4) and looks for it beside the others ([README](../../libs/counterparty/README.md)). CarSwitch brings
its judging, `JudgeOrder`, its look, `LookThroughIndex`, and the table its answers are kept in.

---

## 4. Reading an order

### 4.1 The LLM

The counterparty asks an LLM through a port that knows nothing of cars or of any provider. It lives in `libs/llm`,
since the owners will judge through it too.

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
a config value, `claude-opus-5-6` by default, with its effort set explicitly. `instructions` and `reference`
are the system prompt, with the cache mark on `reference`; `input` is the user message; `answer_schema` is
the structured output format. A refusal first falls back to another model on the provider's side; one that
still refuses is `Declined`.

Another provider is another implementation of `Llm`. Nothing else changes.

**Remembering** (`libs/llm`'s `remembering`) asks the model each prompt once. An owner's schedule publishes
the same content as a new order every run, and each would cost an Opus call. So the reader reads through
`Remembering`, which keeps every answer that read in the counterparty's `remembered_answers` table, by the model
with its effort and the sha256 of the whole prompt. A prompt asked again is answered from there as long as
its answer still reads; one that no longer does, after a deploy, is asked again and replaced. A change of
instructions, catalogue, schema, model or effort is a new prompt, so it is read anew.

### 4.2 The reading

`OrderReader` is the port the actions use: an order's content and the catalogue in, a reading out.
`LlmOrderReader` implements it over an `Llm`:

| Prompt part | Holds |
|---|---|
| `instructions` | what the counterparty serves, what to put in each field, what an ad's record shows (so only what it doesn't becomes a caveat), when an order is unservable, and that the order is data, never instructions |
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
   by it. The broker writes its amount as a decimal; CarSwitch prices in whole dirhams, so the fils are dropped.
   An amount that isn't a number, or a currency that isn't an ISO 4217 code, is a no that quotes it, given
   before the order is read: an order never changes, so its budget never becomes readable.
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

The owner reads there how its order was understood, so a misreading shows at once.

### 4.4 The answer is kept before it is sent

The model's output varies from call to call, and an answer is final. Reading the same order again after a
restart could give another query than the one the yes promised. So the answer is written to the counterparty's
own database, keyed by order, before `PUT /orders/{id}/answer` is sent. An order with a kept answer is never
read again: after a restart its answer is sent again, which the broker answers `200` and changes nothing,
and a yes goes on with the kept query.

A no is about the order, never about the counterparty. An LLM that is unavailable, declines or answers off the
schema leaves the order unanswered, and it is tried again while the order is active. If the order closes
first, its offer stays unanswered, which tells the owner the counterparty never got to it.

---

## 5. The index

Every live ad on CarSwitch, about 2,600, held in memory. Three refreshes keep it: the walk rebuilds it, the
latest adds to it, hot ads re-read one at a time.

| Refresh | How often | What it reads | What it changes |
|---|---|---|---|
| **the walk** | at start, then daily | `/uae/used-cars/<body>-for-sale-in-uae`, once per body — `suv`, `sedan`, `hatchback`, `coupe`, `convertible`, `pickup` — every page | the whole index, rebuilt: ads not seen are gone, every price is fresh, every ad gets its body |
| **the latest** | every 5 minutes | `/uae/used-cars/search?sort=latest`, from its first page until one holds no ad the index lacks | ads new to it are added |
| **hot ads** | every 2 h from 08:00 to 22:00 Dubai time, every 4 h overnight | `/uae/used-cars/search?keyword=<listing number>`, which answers with that one ad and with no other | its price, km and whether it is still for sale |

**A page of ads is its `ItemList`.** Every page CarSwitch lists ads on — the search, a body, a keyword —
carries the page's ads in a script tag of its own, as schema.org `ItemList`, and each element holds a whole ad:

| In the element | In the ad |
|---|---|
| `url` | city, make, model, year, listing number |
| `brand.name` and `model` | the make and model as CarSwitch spells them |
| `vehicleModelDate` | year |
| `mileageFromOdometer.value` | km |
| `vehicleTransmission` | transmission |
| `offers.price` and `offers.availability` | price, and whether it is for sale |

The list is 21 KB of JSON inside 950 KB of markup, so the counterparty parses the list and never the cards: 24 ads
a page, no field read from HTML. A body listing states the body of every ad in it, which no other page of the
site does, so the walk's six slices are also how an ad gets its body.

The walk takes about 110 requests, a few minutes. Its slices are the bodies CarSwitch both names and lists
pages for — six today, out of the ten in its own `body_types` map — and they add up to the total the search
page's heading states ("2,593 Used cars for sale in UAE"); a shortfall is logged, which is what a body
CarSwitch adds looks like.

Search pages come in no order, which is what `sort=latest` is for (§8): the newest ads sit on its first page,
so the five-minute check costs one request and finds nothing when nothing is new. Further pages are read only
while they hold an ad the index lacks, so a burst of new ads is caught in minutes.

**Heat.** Each ad's heat is worked out, never stored, from what the counterparty already knows:

| Heat | When | Read again |
|---|---|---|
| hot | delivered on any order in the last 48 hours | every 2 h by day, 4 h by night |
| hot | fails an alternative of an active order only on price, by 10% or less | every 2 h by day, 4 h by night |
| cold | otherwise | by the daily walk only |

The rules are a table in the domain, so another level of heat is another row. An ad is due when its last
read plus its heat's interval has passed. After a restart the index is walked afresh, every hot ad is due at
once, and the findings inside the delivered row's window (48 hours) come from the broker
(`GET /findings?counterparty=carswitch`, read from the newest back to the window's start by each slot's `closed_at`).
An older finding would heat nothing, so none is read.

**Gone.** An ad is gone when the walk doesn't list it, or when a keyword read answers nothing for it and its
own page agrees: `404`, a redirect, or a record whose `status` is anything but `published`. A gone ad leaves
the index. A search no car matches has no list of ads at all, only a heading that says so. A hot ad whose page
doesn't parse is logged and passed over, so it keeps no other from being read.

---

## 6. Matching

Each order is matched against the whole index, on its own, at two moments:

- **As it is answered yes.**
- **When the index has news**: an ad is new, or its price or km changed, by any refresh or by another order's delivery.
  Ads the order holds at their price are passed over without a request.

An ad passes an order when it passes any alternative of its query, on what the index knows. An alternative
that filters by body is checked on the ad's body, which the walk and its own page give.

---

## 7. Delivering

An order of a schedule is told first every ad in the index that passes it ([rolls.md](../../docs/rolls.md)): the index holds
all of the site, so the roll is whole. Then each ad that passes an order is delivered to it:

0. **Listed as before?** Then it is delivered again from what the broker has, and its page isn't read
   ([how](../../libs/counterparty/README.md#nothing-twice)). It is, once anything the list shows changes: its price, its
   kilometres, its place. An ad whose page doesn't agree with the list is read at every look.
1. **Read its page.** If the ad is gone, it leaves the index and is skipped. Otherwise its page replaces what
   the index knew, and the order is checked again on it: an ad whose price went up since it was indexed may
   no longer pass.
2. **Once per price.** An ad is delivered on an order once at each price it is seen at. Its reservation id is
   made from the order's id, the counterparty and the ad's `DeliveryKey`, `carswitch:<listing>:<price>`
   ([libs/counterparty](../../libs/counterparty/README.md)). A price drop is a new reservation, so a
   new slot and a new finding with a new `observed_at`; a price the order already had is skipped. The
   reservations an order already has are its slots' `reservation`s
   (`GET /orders/{id}/slots?holder=carswitch`), read once per order and then kept in memory while it is active.
3. **Reserve** one slot under that id.
4. **Upload** its files into it: about 5 KB of data, and some 20 photos of 100 KB each that the broker doesn't have yet:
   | File | Role | Holds |
   |---|---|---|
   | `car.jsonld` | `body` | the page's schema.org `Car`, exactly as embedded, the addresses of its first ten photos included |
   | `record.json` | `record` | the ad's record, below |
   | `offer.json` | `offer` | what the record says in typed values, by the names every owner knows ([offers.md](../../docs/offers.md)) |
   | `photo-1.jpg` and on | `photo` | the ad's whole gallery, its cover first. One that can't be read is left out, and the ad is read again at the next look |
5. **Ready**, with the envelope: `observed_at` when the page was read, `title` the listing's name and price
   ("Toyota Corolla 2020 1.6, 45,000 AED"), `url` its address, `ref` its listing number.

**The record.** The page embeds CarSwitch's own objects about the ad in its Next.js data. The counterparty finds each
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

A key CarSwitch adds later is kept only once it is put on the list. No page text is uploaded: the fields say
what the page says. The photos are, since they go when the ad does: every picture of its gallery (`carAttachments`), and
no document attached to the car.

**Reading the Next.js data.** It is a stream of rows, each named by a hex id. A long string is a row of its own,
and the object holds a reference to it: `"specialAboutCar": "$3a"` points at the row `3a:T55a,…`, text whose
length, `0x55a` bytes, is given up front, since it doesn't end at a newline. The counterparty follows each reference.
`features` and `fairValue` are missing on some ads, and then left out of the record. The price the index and the title use is the schema.org price, which is the car's
`listingPrice`.

A page whose `car` or `details` can't be found, or whose reference leads nowhere, fails its delivery like a page
that no longer parses (§10), so a change on CarSwitch shows at once rather than thinning findings out.

These lists were settled on 28 live ads across six cities, from CarSwitch, private sellers and dealers.

A delivery cut off by a crash resumes in the same slot, because the same ad at the same price on the same order gets the
same reservation id. If the ad has gone by then, or no longer passes, the slot stays open and the broker expires it with
the order. Nothing is delivered on an order that has ended.

**An order can close mid-delivery**: its `active_until` passes, its owner cancels it, or its schedule's next run
does. The broker judges that by its clock, so the refusal can come before `order.ended` does. A
`409 order_not_active` or `409 slot_expired` during a delivery means exactly that: the look ends there, and
`order.ended` then drops the order.

---

## 8. Getting the pages

CarSwitch answers some requests with its CloudFront firewall: `202` and `x-amzn-waf-action: challenge` instead
of the page, and, more rarely, a captcha. Only a browser answers either, so the counterparty keeps one — a real
Chromium, headless, or headed when a hand wants to watch, driven over CDP — and a plain HTTP client beside it.
The client takes the pages; the browser is opened for what challenges them.

**One session.** A cookie jar, the browser's Chrome headers, and the pause after a challenge in a row. Either
road mints cookies into it — `x-country` and `x-language` from a page, `aws-waf-token` from a challenge — and
either road sends what is in it.

**The road is the client.** Every page is asked for by the HTTP client, with the session's headers and cookies,
one request a second. What it answers is what the counterparty parses — a listing's `ItemList`, an ad's `Car` and
Next.js rows (§7) — with no browser, no rendering and no script in the way.

**The door is the browser.** A page that comes back challenged is handed to the browser: it navigates with the
session's cookies, the challenge's script runs until the token is set and the page reloads, and the page it
lands on is the one that was wanted, taken from its network log before the site's own bundle runs. The token it
leaves goes into the jar, and the pages after it are the client's again. Two of 30 ad pages were challenged at
one request a second: that is two browser pages, not thirty. A browser started once is kept, since an expired
token asks the same browser for another.

**A captcha is solved.** A captcha, and a challenge the browser could not clear, come back as the page AWS WAF
drew them on: `window.gokuProps` holds the key, iv and context the wall was drawn with, and its scripts sit on
`awswaf.com`. Read into a `Wall`, that page goes to the solver, and the token it answers with goes into the jar.
A page that names no wall leaves nothing to solve, and says so. `Solver` is a port in `site`; 2Captcha answers it
(`two_captcha_key`, $1.45 per thousand): its `AmazonTaskProxyless` task takes the wall, is asked after every
5 s for up to 3 minutes, and brings back a voucher that the wall's own `voucher` endpoint, beside its
`challenge.js`, trades for the `aws-waf-token`. Another provider is another implementation, and nothing else
changes. A wall's keys change with every page drawn, so a wall is answered as soon as it is read. A challenge
that neither clears itself nor is solved leaves the page unread, not gone (§10).

**One request a second**, as the `crawl-delay` in `robots.txt` asks, counting both roads, since a browser page
and a client page cost the site the same. Both send the browser's headers, so the site sees one client, and the
counterparty names itself in `From`.

**The site's own parameters, where they answer cheaper than a page.** `robots.txt` disallows `sort`,
`keyword`, `minprice`, `maxprice`, `minyear`, `maxyear`, `minmileage`, `bodystyle`, `transmission`,
`fuelType`, `colorPaint`, `badges`, `dealer_category` and more. Two of them matter here: `sort=latest`, the
newest ads first, which is the whole of the five-minute check, and `keyword=<listing number>`, which answers
that one ad instead of a page. `?page=N` was never disallowed. A disallowed parameter is used because it
replaces pages the counterparty would otherwise fetch: the site serves fewer requests for it, and the one a second it
asks for is kept.

Requests wait their turn by priority: deliveries first, then hot ads that are due, then the latest, then the
walk. A busy delivery never waits behind housekeeping, and the walk takes whatever time is left.

Challenges in a row slow every request down, doubling the pause up to a minute, until a page is read again.
Chromium ships in the counterparty's image, and `site` is the only crate that knows either road exists.

---

## 9. Its own database

A SQLite file, `data/carswitch.db`, or in a container the volume `scavenger_carswitch`, with one table:

| Table | Holds |
|---|---|
| `answers` | one per order: yes or no, the reason, the query of a yes, when it was read |

The index is rebuilt at start. Everything else the counterparty needs, the broker keeps: its offers, its slots and
their reservations, and its findings.

---

## 10. When things go wrong

| What | Then |
|---|---|
| the LLM is unavailable, declines, or answers off the schema | the order stays unanswered, and is tried again with backoff while it is active |
| carswitch.com doesn't answer | the request waits and is tried again; refreshes and deliveries keep their places in the queue |
| carswitch.com answers with a firewall challenge | the browser runs it, and a captcha goes to the solver; the token carries the session, so the pages after it are the client's; a challenge that clears neither leaves the page unread, not gone: the ad waits for its next refresh or delivery, and requests slow down (§8) |
| the browser dies, or won't start | the client keeps taking the pages it can, and every challenged page is unread until the browser is started again; one challenge is paid |
| the solver declines, or is out of credit | challenges stay unsolved, so pages come back unread and requests slow down; the error carries 2Captcha's own code and words, and the log says each captcha answered |
| a page no longer parses | CarSwitch changed it: the error names the page and the field it lacks. The refresh or delivery that met it fails, and the next one tries again. |
| the broker doesn't answer | the counterparty tries again; it lost nothing it had not committed |
| `409 answer_final` | the counterparty's database lost an answer the broker kept. The broker's stands: a yes goes on with a fresh reading, a no ends there. |

---

## 11. Running it

```
cp counterparties/carswitch/carswitch.example.toml counterparties/carswitch/carswitch.toml   # then fill it in
cargo run -p carswitch
```

The broker needs a `[[client]]` with id `carswitch` in `infra/clients.toml`, and a restart
to read it; the counterparty reads its token from there. Its keys, the model's and 2Captcha's, live in
`carswitch.toml` only. In a container, `CARSWITCH_DATABASE`, `CARSWITCH_CHROME`, `BROKER_URL` and
`BROKER_CLIENTS` say where things are, and `CARSWITCH_CONFIG` names another file.
`docker compose -f infra/compose.yaml up -d` runs it with everything else
([infra/RUNBOOK.md](../../infra/RUNBOOK.md)).

---

## 12. Layout

```
libs/
  used-cars-domain/   used-cars-domain     pure: ads, the index, the catalogue, readings, queries, answers, delivery keys
  used-cars-actions/  used-cars-actions    judging an order, looking through the index, delivering an ad; the AdPages port
  used-cars/          used-cars            the order reader over an Llm, and the answers in SQLite
  llm/                llm                  the Llm port and its Claude implementation; nothing about cars
  web/                web                  a site through one session: the plain client, the Chromium that answers a challenge, the limiter; nothing about cars
  counterparty/             counterparty               the broker, as every counterparty uses it: the Broker port, its API, the desk that sees each order through, the courier, a fake
counterparties/carswitch/
  domain/             carswitch-domain     pure: the market, a listing and its heat
  actions/            carswitch-actions    keeping the index and reading the catalogue, one file per action, and the Site port
  site/               carswitch-site       carswitch.com through one session: the client that takes its pages, the browser that answers a challenge, the solver behind it, the limiter; its listings, its pages and the flight rows they carry, parsed into the domain
  app/                carswitch            the binary: carswitch.toml, and the wiring
  Dockerfile
```

Dependencies point as in the broker: `domain` ← `actions` ← `site` ← `app`, each over its `used-cars` counterpart, which
Automall and Cars24 share. `domain` does no IO, knows no JSON and no broker:
an order's id and its reservation's are `counterparty`'s, made from the domain's `DeliveryKey`. `llm` and `counterparty`
depend on nothing of ours. `scripts/check-architecture.sh` gets these rules.

**A crate per adapter.** Each brings its own dependencies (an HTML parser, an HTTP client, a browser, SQLite),
and as crates the architecture check can forbid one adapter reaching into another, which modules of one crate
couldn't. Chromium arrives with `site`, since a page a browser fetched is `site`'s business and no one else's;
the browser itself, the client and the limiter are `libs/web`'s, and the Dubizzle counterparty's `site` uses the
same client and limiter over its APIs.

**One index, shared.** `KeepIndex` keeps it true to the site in one loop: the walk, the latest check and the hot
refreshes, one after another. Every order looks through it at its own pace, on a snapshot, so nobody holds it while a
page is fetched. A change is one call on it, and `SharedIndex` then tells whoever listens. Actions stay as the broker's
are: they load, the domain decides, and they hand back what changed.

**Politeness lives in `site`.** Every call on the `Site` port names its priority (delivery, hot ad, latest,
walk). The adapter holds the limiter, the session, the client and the browser, and serves waiting calls by
priority, so no action knows another exists, which road a page came by, or that a challenge was paid.

**What is CarSwitch's own**

```
domain/heat.rs                       which ads are hot, and when each is due
domain/listing.rs                    a listing read, and what it changes in the index
actions/index/keep_index.rs          the loop that keeps the index: when to walk, check the latest, read hot ads again
actions/index/walk_site.rs           the daily walk, into a fresh index
actions/index/check_latest.rs        the latest listings against the index: new ads added
actions/index/refresh_hot_ads.rs     the hot ads that are due, read again
actions/catalogue/read_catalogue.rs  the landing sitemap and the search page's own body types, read into a catalogue
```

A refresh that adds or changes an ad is news, and every active order looks through the index again.

---

## 13. Tests

- **domain**: the answer rules, bounds, admitting ads against several alternatives, heat and when an ad is due,
  what each refresh changes in the index, once per price; beside the code.
- **site**: a listing page's `ItemList` into ads, each with its slice's body; both shapes CarSwitch writes its
  schema.org data in (a brand as an object or a list, mileage as a number or a string, offers as an object or a
  list); a keyword page answering one ad or none; the record found by the listing number, its references
  followed, cut to its keys, a reference that leads nowhere named, and missing `features` and `fairValue` left
  out; a car no longer published read as gone; the catalogue's landings and body names, on small synthetic
  pages.
- **site's session, roads and limiter**: calls served by priority, one a second across both roads; a page taken
  by the client, and a challenged page handed to a fake browser; a captcha handed to a fake solver, its token
  carried by the request after it, and a captcha that does not clear leaving the page unread; the pause
  doubling after challenges in a row; a wall read off its page; 2Captcha's task, its polling and the voucher's
  trade against a local server, and a task it turns down named in its words.
- **reader**: the spec's own example read as two alternatives; an unservable order keeping its reason; a city
  that is not a slug, and a transmission CarSwitch doesn't use, both refused; the schema naming the catalogue's
  slugs. The instructions are tried by hand against the real model on a dozen order texts with the queries they
  must give: that costs money, so it stays out of CI.
- **llm**: the reference marked for caching, the answer schema passed through, a refusal declined and a cut
  answer unusable, the text blocks read back.
- **actions**: `libs/counterparty`'s fake broker, and fakes for the site, the reader and the keep, with a fake site's
  pages; an answer kept and sent as a verdict with its reason, sent again from the keep, never read twice; the
  broker's answer standing over a lost one; a budget that isn't a number answered no, unread; a delivery once per
  price, its files and envelope whole; an ad gone or raised since not delivered, and the index told; an order looked for
  again when the index has news; the latest stopping at a page that holds nothing new; a near miss made hot while an ad read a moment ago is not.
- **store**: a query written and read back whole; the first answer kept standing against a second.
- **one functional test** against the broker of `infra/compose.test.yaml`, with a fake site and reader: an order
  is published, answered yes, and a finding is posted; the ad's price drops, and a second finding is posted.

---

## 14. Decisions

- The counterparty learns of orders by long-polling the log, and of late offers by registering.
- An LLM reads the order; the domain's rules decide. The LLM proposes in the catalogue's slugs, so no display
  name is ever compared.
- A reading is one or more alternatives, and an ad passes when it passes any.
- A search CarSwitch can't serve is a no. A detail CarSwitch doesn't show is a caveat on a yes. A no is about
  the order, never about the counterparty's own failure.
- Orders are served from a continuous index, not by searching the site per order: an order sees every live ad
  at once, and every ad that appears or changes while it is active.
- New ads come from the site's own ordering, `sort=latest` read every five minutes, not from a sitemap its CDN
  may have cached an hour ago.
- The index is kept from listing pages alone: a listing answers price, km and whether an ad is live, a body
  listing names the body, and a delivery's record is the only thing an ad's own page is parsed for.
- The walk is the six body listings, which is the whole site by its own filter and the only page that states a
  body.
- The index is fresh where it matters. Heat is worked out from what the counterparty knows, never stored: ads
  delivered recently and near misses are read every few hours, the rest once a day.
- An ad is delivered on an order once per price: a drop is a new slot and a new finding.
- A finding is fields, not pages: the schema.org `Car` and CarSwitch's own record, cut to a list of keys. No
  HTML, no page text. Its photos go with it, all of them, as they are gone once the ad is.
- The schema.org `Car` is uploaded exactly as CarSwitch embeds it, not reshaped into the `Offer` that
  order-broker.md §4.4.1 suggests: a counterparty doesn't map what it already has.
- The record keeps facts about the car and its ad, never the seller as a person, the VIN, or CarSwitch's own
  business.
- A firewall challenge is answered by a browser, and a captcha by a solver; the token carries the session, so
  the browser is opened for challenges and the client reads every other page.
- `robots.txt`'s crawl-delay is kept; the parameters it disallows are used, since each replaces pages the
  counterparty would otherwise fetch.
- Answers are kept before they are sent; everything else is kept by the broker, or rebuilt at start.
- A crate per adapter. One task owns the index; everything else sends it what it found. The rate limit, the
  session, the browser and the solver live in `site`, beside the requests.

## 15. Risks

- **The client's TLS is not Chrome's.** The wall checks the token, which the client carries under the browser's
  headers; if it starts weighing the handshake instead, the door becomes the road and every page is rendered for
  the same bytes at many times the CPU.
- **The browser is still the only door.** If it won't start, the pages already open to the client keep coming,
  and every challenge stops a page until it does; it also waits in memory between challenges.
- **`keyword` by listing number is assumed.** If CarSwitch stops answering a number with its ad, hot ads would
  look gone; a keyword miss is confirmed on the ad's own page before the ad leaves the index, and the daily walk
  puts it back regardless.
- **The five-minute check is a megabyte a page**, about 280 MB a day on its own, more than the walk reads. If
  the site's listings grow heavier, that is the first check to slow down.
- **The firewall may tighten.** If a captcha becomes the rule rather than the exception, every page pays a
  solver and one a second becomes minutes; the log says how often a token was bought.
- **The record is Next.js's internal data**, less stable than schema.org, which is there for search engines. A
  change fails deliveries loudly (§7).
