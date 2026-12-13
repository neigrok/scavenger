# Dubizzle finder

Finds what an order asks for on [dubizzle.com](https://uae.dubizzle.com) in the UAE: cars and other vehicles,
property to rent or buy, and everything else for sale. It reads nothing for nobody. An LLM reads each order it
is offered into the searches a person would type into Dubizzle's search box; those searches are run as the
order is answered yes, then again every 10 minutes for two days, and every listing they bring that's new is
delivered. When the two days are up the searches are dropped, and with no order to serve the finder makes no
request at all.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes: its searches, hot for 2 days
                                                                                 │
 dubizzle.com ◄── each hot search, newest first, every 10 min ◄─────────────────┘
       │
       └──► what's new to the search ──► the hot orders that want it ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`dubizzle`, with the role finder.

---

## 1. Scope

**Serves:** anything Dubizzle lists in the UAE under Motors, Property for Rent, Property for Sale and
Classifieds, priced in AED.

**Doesn't:** jobs, services, community posts, anything abroad, or a budget in another currency (Dubizzle
prices in AED, and the finder doesn't convert). Judging the listings it delivers is the seeker's job.

---

## 2. Answering an order

```
order ─► reader (Opus 5.5) ─► searches ─► rules ─► answer (+ query) ─► kept ─► sent
```

The reader proposes `search`, one or more searches, each a section, the words to type, the most it may
cost and an emirate (or the whole UAE), with caveats; or `unservable`, with a reason. The domain decides:

- `unservable` is a no, in the reader's words.
- No searches, or a search with no words (it would find everything in its section), is a no.
- The order's budget stands over a price read from its text, and caps every search. A budget outside AED is a
  no that names its currency; one that can't be read is a no that quotes it, given before the order is read.
- Two searches spelled alike (case, spacing) are one.

A yes names what it watches, and for how long: *Watching Dubizzle for "toyota corolla" in Motors, up to 40,000
AED, in Dubai, for two days. A listing may not say the service history: that's yours to judge.*

Following the broker, keeping the answer before sending it, sending a kept answer again, and retrying an order
that couldn't be answered are `libs/finder`'s, shared with every finder (`FollowOrders`).

---

## 3. Hot searches

An order's query carries its searches and when they go cold: two days after the order was published, as the
broker says, so a restart doesn't make them hot again. A search is hot while one open order that is still
within its two days wants it; two orders asking for the same search share it.

- **As an order is answered yes**, it is handed what its searches already found, and the ones not read yet
  are read.
- **Every 10 minutes** (`search_every_minutes`), the searches no order keeps hot are dropped with what they
  found, and each hot one is read again.

A read goes newest first and stops at the first page that brings nothing the index doesn't already have for
that search, or at its last page, or three pages deep: the first read of a search takes what Dubizzle lists
for it now, within reason, and later reads only what was posted since. A listing is new to a search once,
and again when its price changes. The index lives in memory: a restart reads every hot search anew, and the
broker's reservations keep a listing from going to an order twice.

---

## 4. Delivering

A new listing goes to every hot order whose search found it, if its price is still within that search's.
Its own page is read first: a listing gone since, or now priced past the search, is let go. A delivery is a
slot with:

- `listing.json`, role `record`: its id, title, price, url, location, when it was posted, its description, the
  details the page lists by name, and every photo's address;
- up to four photos, `photo-1.jpg` and on, role `photo`.

Its envelope's title is the listing's title and price, its url the listing's page, its reference the
listing's id. The item reserved is the listing at its price (`dubizzle:<id>:<price>`): a price drop is
delivered again. A delivery that fails is tried again every minute while its order is open.

---

## 5. The client

`site/` is dubizzle.com as the finder reads it, behind the `Site` port in `actions/src/site.rs`:

```rust
async fn search(&self, search: &Search, page: u32) -> Result<Found, SiteError>;   // newest first, from page 1
async fn listing(&self, listing: &Listing) -> Result<Option<ListingPage>, SiteError>;  // None once it's gone
async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
```

The finder decides what to search and when; the client only fetches and reads pages, and keeps its own pace.
`SiteError::Unread` is a page that didn't come (network, refusal, challenge) and is asked for again later;
`SiteError::Changed` is a page that came but no longer reads as expected. The types it fills in live in
`domain/src/search.rs` and `domain/src/listing.rs`.

Every page comes through a real Chromium: Imperva's Incapsula answers a plain client with *Pardon Our
Interruption*, so the browser runs the challenge's JavaScript, keeps the cookies it sets, and reads the page
after the reload. The client then reads the state Dubizzle embeds in `__NEXT_DATA__` rather than its markup:

- a search's `listings/fetchListingDataForQuery/fulfilled`, sorted newest first. Dubizzle counts its pages
  from 0: a page numbered other than the one asked for is `Changed`, not read as another;
- a listing's `listings/detailRequest/fulfilled`, or a property's `listings/detailPropertyRequest/fulfilled`.

A listing is gone when Dubizzle answers its address with 404 or 410, shows its not-found page, or sends it to
search results; a page that shows neither a listing nor one of those is `Changed`, so a change on Dubizzle's
side is logged, not taken for every listing gone. Any other status is `Unread`. An Incapsula block
(*Request unsuccessful*) isn't asked again, and like a challenge it slows every read after it.

Photos go straight to `dbz-images.dubizzle.com` through the plain client, which the image host doesn't
challenge. A search's address is `/{section}/search/?keywords=…&city=…&sorting=date_desc&page=N`: classifieds
live under `/classified/`, property under `/en/property-for-rent/residential/` or
`/en/property-for-sale/residential/`. Dubizzle's server applies the words and the city from an address but no
price cap: with `price_max=40000` in it, the state still lists cars at 88,000. The cap is the finder's own. The index keeps every listing a page shows, since that's what tells a read where to
stop, and answers only with those within the cap. The browser is found by itself unless `chrome` names it; the Dockerfile
installs one as CarSwitch's does.

---

## 6. Running it

Its client `dubizzle` in `infra/clients.toml`, and its settings in `finders/dubizzle/dubizzle.toml`, copied
from `dubizzle.example.toml`: the model key is the only one it needs.

```
cargo run -p dubizzle
docker compose -f infra/compose.yaml up -d --build dubizzle
```

It keeps its answers in its own SQLite file, `data/dubizzle.db` (in a container, the volume
`scavenger_dubizzle`): an order is read once, however often it is offered.

---

## 7. Layout

```
domain/   pure: searches and their sections and emirates, listings and their pages, the reading, the query
          and its two days, the answer and its reason, the index of what the hot searches found
actions/  one file per action, over the ports: the site, the order reader
site/     the client: dubizzle.com's pages, read into the domain
reader/   Claude: the order reader, its instructions and schema
store/    sqlx SQLite: the answers
app/      the binary: config, the daemon
```

`domain` ← `actions` ← `site` / `reader` / `store` ← `app`; `libs/finder` (the broker's finder side, with the
order flow every finder shares) and `libs/finder-domain` (the answer every finder gives) are shared.
`scripts/check-architecture.sh` keeps the arrows pointing this way.

**actions**

```
orders/judge_order.rs          an order read into searches, its budget capping them: what libs/finder keeps and sends
searches/hot_searches.rs       the searches the open orders keep hot now, and the orders each is run for
searches/read_search.rs        a search, newest first, until a page brings nothing new
deliveries/deliver_listing.rs  its page read; reserve, upload its record and photos, ready
```

---

## 8. Limits

- How well a listing fits is Dubizzle's search's to say: the finder checks only its price.
- The first read of a search goes three pages deep; what Dubizzle lists past that isn't seen. A price cap
  narrows what's delivered, not what's read: three pages of a capped search hold fewer listings that fit.
- Dubizzle lists Al Ain apart from Abu Dhabi: a search in Abu Dhabi doesn't read it.
- Property is read under its residential pages; commercial space isn't read.
- Every page needs a Chromium where the finder runs; without one, no page is read.
