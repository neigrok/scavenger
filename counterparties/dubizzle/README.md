# Dubizzle counterparty

Finds what an order asks for on [dubizzle.com](https://uae.dubizzle.com) in the UAE: cars and other vehicles,
property to rent or buy, and everything else for sale. It reads nothing for nobody. An LLM reads each order it
is offered into the searches a person would type into Dubizzle's search box; those searches are run as the
order is answered yes, then again every 10 minutes for two days, and every listing they bring that's new is
delivered. When the two days are up the searches are dropped, and with no order to serve the counterparty makes no
request at all. A market order ([market-orders.md](../../docs/market-orders.md)) is read the same way, and told once:
everything its searches list, cheapest first, the cheapest read on their own pages.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes: its searches, hot for 2 days
                                                                                 │
 dubizzle.com ◄── each hot search, newest first, every 10 min ◄─────────────────┘
       │
       └──► what's new to the order ──► its page ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`dubizzle`, and registers to take orders.

---

## 1. Scope

**Serves:** anything Dubizzle lists in the UAE under Motors, Rental Cars, Property for Rent, Property for Sale
and Classifieds, priced in AED. A rent is priced for the time its section states: a rental car's for a month,
a home's for a year.

**Doesn't:** jobs, services, community posts, anything abroad, or a budget in another currency (Dubizzle
prices in AED, and the counterparty doesn't convert). Judging the listings it delivers is the owner's job.

---

## 2. Answering an order

```
order ─► reader (Opus 5.6) ─► searches ─► rules ─► answer (+ query) ─► kept ─► sent
```

The reader proposes `search`, one or more searches, each a section, the words to type, that section's filters, the most
it may cost and an emirate (or the whole UAE), with caveats; or `unservable`, with a reason. The domain decides:

- `unservable` is a no, in the reader's words.
- No searches, or a search that would find most of its section, is a no: one with no words, no body and no filter of a home.
- The order's budget stands over a price read from its text, and caps every search for a thing to buy. It
  names no time, so a rent (Rental Cars by the month, Property for Rent by the year) keeps the price the reader
  made of the order's text for its section's period. A budget outside AED is a no that names its currency; one
  that can't be read is a no that quotes it, given before the order is read.
- Things are held to what the order insists on, by Dubizzle's own filters. Each section has its own, one type each in
  `domain/src/filters/`, and `Sought` ties a section to them, so a sofa can't be asked for by its bedrooms:

  | Section | Filters |
  |---|---|
  | Motors (`car.rs`) | body, year, kilometres, specs, transmission, fuel, seats, colour, seller |
  | Rental Cars (`rental_car.rs`) | body, year, transmission, fuel, seats, colour |
  | Property for Rent, for Sale (`home.rs`) | kind, bedrooms, bathrooms, size, furnishing, completion, lister |
  | Classifieds (`goods.rs`) | usage, age, condition |

  What the order only prefers (`"hard": false`, "ideally") is a caveat, since what a filter drops is never seen. A filter
  Dubizzle doesn't list makes the reading unusable.
- Two searches spelled alike (case, spacing) are one.

A yes names what it watches, and for how long: *Watching Dubizzle for "toyota corolla" in Motors, from 2021, up to
90,000 km, GCC Specs, up to 40,000 AED, in Dubai, for two days. A listing may not say the service history: that's yours to judge.*

A market order is read by the same reader into the same searches, with no price: a market is of everything they list.
Its caveats are what the searches can't check, and are told with the market: *Telling the market of "tesla model 3" in
Motors, in Dubai. Not checked: no accidents, which some listings don't say.*

Following the broker, keeping the answer and sending it, and looking for each order beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty.

---

## 3. Hot searches

An order's query carries its searches and when they go cold: two days after the order was published, as the
broker says, so a restart doesn't make them hot again.

- **As an order is answered yes**, its searches are read. Each order's are its own, and wait for no other order's.
- **Every 10 minutes** (`search_every_minutes`), while it is hot, they are read again. One read after its two days, as
  after a restart, is the last.

A search is what Dubizzle's own box and filters take: a section, words, the section's filters, the most it may cost, an
emirate. A class of car is read as its bodies, since a seller picks "Sedan" from a list and seldom writes it.

A read goes newest first and stops at the first page that brings nothing the order's search hasn't found before, or at
its last page, or a thousand listings deep: the first read of a search takes what Dubizzle lists for it now, which is all
there is of one model and the newest of a whole class, and later reads only what was posted since. The answer to the order
says so. A listing is new to an order once, and again when its price changes. What an
order's searches found lives in memory: a restart reads them anew, and the slots the order holds keep a listing from
going to it twice.

---

## 4. Delivering

A new listing goes to the order whose search found it, if its price is still within that search's.
Its own page is read first: a listing gone since, or now priced past the search, is let go. A delivery is a
slot with:

- `listing.json`, role `record`: its id, title, price (`price_aed`, and `rent_period`, "a month" or "a year",
  for a rent), url, location, when it was posted, its description, the details the page lists by name, and
  every photo's address;
- `offer.json`, role `offer`: the same in typed values, by the names every owner knows ([offers.md](../../docs/offers.md)).
  What the page lists a car has is a flag for each thing, and a business that sells is named, a person isn't;
- all its photos, `photo-1.jpg` and on, role `photo`. One that can't be read is left out, and the listing is read again at
  the next look.

Its page is opened only when a search shows it for the first time or shows it changed: title, price, address, place, date and particulars. A listing
shown as before is delivered again from what the broker has, and of one that changed only the photos not sent before are
fetched ([how](../../libs/counterparty/README.md#nothing-twice)).

Its envelope's title is the listing's title and price, with its period for a rent, its url the listing's page, its reference the
listing's id. The item reserved is the listing at its price (`dubizzle:<id>:<price>`): a price drop is
delivered again. The order is owed a listing whose delivery failed, and gets it at the next read, within seconds at
first and then less and less often.

An order of a schedule is told first all its searches list within their price ([rolls.md](../../docs/rolls.md)), once each
of them was read. The roll is whole when each was read to its last page, and isn't when one lists a thousand or more,
past which Dubizzle doesn't page.

---

## 5. A market

A market order's look reads each of its searches as Dubizzle lists them, newest first, 250 to a page and eight pages
deep: the newest 2,000 listings. A word matched only with a typo is left out ("petrol" for "patrol"), unless nothing
matches as typed. Each listing is in the market once, at the price the search shows, with the particulars its section's
prices move with:

| Section | Particulars |
|---|---|
| Motors, Rental Cars | year, kilometers, regional specs |
| Property for Rent, for Sale | bedrooms, bathrooms, size, furnished, and the place |
| Classifieds | condition, usage, age |

The 100 cheapest are read on their own pages, as a delivery's are, so their lines have what the seller wrote: that is
where a dead battery is. One gone since is left out; one whose page no longer reads keeps the search's line. One whose
page didn't come fails the look, which is tried again whole, so a market is never told without its cheapest.

The market is one finding, reserved under the name `market` alone, with `market.txt` and `listings.jsonl` written by
`counterparty_domain::market` as every counterparty writes them. Then the order is done with: it is told once.

---

## 6. The client

`site/` is dubizzle.com as the counterparty reads it, behind the `Site` port in `actions/src/site.rs`:

```rust
async fn search(&self, search: &Search, page: u32) -> Result<Found, SiteError>;  // newest first, from page 1
async fn all_listed(&self, search: &Search, page: u32)                         // the same for a market, 250 to
    -> Result<Found, SiteError>;                                                 // a page, with their particulars
async fn listing(&self, section: Section, listing: &Listing)                    // in its search's section,
    -> Result<Option<ListingPage>, SiteError>;                                   // None once it's gone
async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
```

The counterparty decides what to search and when; the client only fetches and reads answers, and keeps its own pace: four
requests at once at most, a quarter of a second apart, for all the orders together
([how](../../libs/counterparty/README.md#asking-a-site-politely)). Photos come from another host and are fetched eight at once.
`SiteError::Unread` is an answer that didn't come (network, refusal, a non-200) and is asked for again later;
`SiteError::Changed` is an answer that came but no longer reads as expected. The types it fills in live in
`domain/src/search.rs` and `domain/src/listing.rs`.

No browser is needed. Dubizzle's pages are served behind Imperva, but the data behind them comes from two
APIs that are not:

- a search is Algolia's public index for the section, `by_added_desc_motors.com` (rental cars too),
  `by_added_desc_classified.com`, `property-for-rent-residential.com` or
  `property-for-sale-residential.com`. The request carries the words, the section (Motors leaves out
  `motors/rental-cars`, which is all Rental Cars searches), the emirate (`site.id` for motors, rental cars and
  classifieds, `city.id` for property), the section's filters (`site/src/pages/filters.rs`), the most it may cost and
  the page. A rental car is let through when its rent for a day, a week or a month could be within the most, and its rent
  for a month is settled on delivery. Cars and homes state nearly all they are filtered by, so they are asked for by what
  is wanted; about one rental car in six states no body, and a search for a class of them misses it. Goods differ by kind,
  as a phone has no usage and a pet no condition, so what isn't wanted is left out instead, and a thing that doesn't say
  stays in. A filter by a name the index doesn't know finds nothing rather than failing: the ignored live tests in
  `site/src/lib.rs` tell whether the names still hold. Algolia counts pages from 0 and the counterparty from
  1; a page numbered other than the one asked for is `Changed`;
- a listing's own page is Dubizzle's listing API, `/{section}/svc/buyer/api/v2/listings/{uuid}/`, for motors,
  rental cars and classifieds. A property's is the same Algolia hit, read by `uuid`, which carries its
  description, every photo and its details. Either way the page keeps the address the search found the listing
  at, the one an owner opens. A listing is gone when that API answers 404 or 410, or when Algolia no longer has
  it; any other non-200 is `Unread`. A page that no longer reads is `Changed`, naming the field at fault, e.g.
  `listing.details.rental_details[0].value.details[0]: missing field rental_type`. A detail is text, a number
  or a yes or no, or text in English and Arabic; one of another shape is left out rather than failing the page.

A rental car is priced by its rent for a month, from the rates its seller shows: the month's rate, or else
four weeks or thirty days of a shorter one, so a car rented only by the day is never priced by a cheaper month
its seller hides. Its hit states `price` for a day and every `*_rental_price`, hidden or not, with
`rental_type` naming those shown; its page leaves `price` empty and lists the rates under
`details.rental_details`, each with `hide`. Both read into one `Rates`, and the page shows them as one detail,
"700 AED a week · 2,000 AED a month".

The Algolia application id and public search key are the ones Dubizzle embeds in its own pages
(`site/src/pages/algolia.rs`). If Dubizzle rotates them, that is the one place to change. Photos go straight to
`dbz-images.dubizzle.com`, which the image host serves without a challenge.

---

## 7. Running it

Its client `dubizzle` in `infra/clients.toml`, and its settings in `counterparties/dubizzle/dubizzle.toml`, copied
from `dubizzle.example.toml`: the model key is the only one it needs.

```
cargo run -p dubizzle
docker compose -f infra/compose.yaml up -d --build dubizzle
```

It keeps its answers in its own SQLite file, `data/dubizzle.db` (in a container, the volume
`scavenger_dubizzle`): an order is read once, however often it is offered. The model's answers are kept
there too, by model and prompt, so a schedule's next run of the same content costs no model call (see
`Remembering` in the CarSwitch README).

---

## 8. Layout

```
domain/   pure: searches, their sections, emirates and filters, listings and their pages, the reading, the query
          and its two days, the answer and its reason, what an order's searches found, what a market's listed
json/     a search as JSON, as the model answers it and the store keeps it
actions/  one file per action, over the ports: the site, the order reader
site/     the client: Dubizzle's search and listing APIs, read into the domain
reader/   Claude: the order reader, its instructions and schema
store/    sqlx SQLite: the answers
app/      the binary: config, the daemon
```

`domain` ← `actions` ← `site` / `reader` / `store` ← `app`, with `json` between `domain` and `reader` / `store`; `libs/counterparty` (its `taking` half: every order
answered and looked for on its own) and `libs/counterparty-domain` (the answer every counterparty gives) are shared.
`scripts/check-architecture.sh` keeps the arrows pointing this way.

**actions**

```
orders/judge_order.rs          an order read into searches, its budget capping them: what libs/counterparty keeps and sends
orders/look_for_order.rs       the counterparty's look: an order's searches run, or its market told
searches/run_searches.rs       an order's searches read, and what is new to it handed over
searches/read_search.rs        a search, newest first, until a page brings nothing new
deliveries/deliver_listing.rs  its page read, and its record and photos handed over
markets/tell_market.rs         all its searches list read, the cheapest opened, and the market handed over once
```

---

## 9. Limits

- How well a listing fits is Dubizzle's search's to say: the counterparty checks only its price.
- Things are held to what their sellers picked from Dubizzle's lists: a car listed with the wrong year or specs is missed,
  or brought wrongly.
- "New" is what a seller calls a thing: a used phone listed as new is left out only when its battery says otherwise.
- Goods aren't filtered by what only their own kind has, such as a phone's storage or a sofa's shape: that is for the words.
- A search is read to its newest thousand listings; what Dubizzle lists past that isn't seen. The filters and the
  price cap narrow what is read.
- Every listing's own page is read before it is handed over, four pages a second for all orders together: a thousand take
  over four minutes.
- Dubizzle lists Al Ain apart from Abu Dhabi: a search in Abu Dhabi doesn't read it.
- Property is read under its residential pages; commercial space isn't read.
- The Algolia key and the listing API are Dubizzle's, not documented: a change there is `Changed` or `Unread`,
  not silently another listing.
