# noon counterparty

Finds what an order asks for on [noon.com](https://www.noon.com/uae-en), noon's shop in the UAE. An LLM reads each
order it is offered into the searches a person would type into noon's search box. Those are run as the order is
answered yes, then again every hour until it ends, and the order is handed each product that is new to it or
clearly cheaper than it was told. With no order to serve, the counterparty makes no request at all.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes: its searches, until it ends
                                                                                 │
 noon.com ◄── each search's first page, every hour ◄─────────────────────────────┘
       │
       └──► what is news to an order: new, or a twentieth cheaper ──► its product ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `noon`,
and registers to take orders.

---

## 1. Scope

**Serves:** what noon.com sells in the UAE, priced in AED: new things of nearly every kind, from noon's own stock
and from marketplace sellers — electronics, home and kitchen, furniture, tools, toys, baby things, clothes, sports,
beauty, books, groceries — and the electronics it sells renewed.

**Doesn't:**
- what noon doesn't sell: cars, homes, rentals, services;
- things only wanted used, unless they are of a kind sold renewed;
- anything wanted outside the UAE, or a budget in another currency: the counterparty doesn't convert;
- markets and reports ([order-content.md](../../docs/order-content.md), `answer`): it answers such an order no.

Judging the products it delivers is the owner's job.

---

## 2. Answering an order

```
order ─► rules ─► reader (Opus 5.6) ─► searches ─► rules ─► answer (+ query) ─► kept ─► sent
```

What no reading could change is answered first, without the model: an order for anything but things on offer is a no,
and so is a budget that isn't an amount in AED, which the no quotes.

The reader then proposes `search`, one or more searches, each the words to type and the most it may cost, with
caveats; or `unservable`, with a reason. It is given [order-content.md](../../docs/order-content.md), so it reads an
order's fields as owners write them. The domain decides:

- `unservable` is a no, in the reader's words.
- No searches, or a search with no words, is a no: it would find anything noon sells.
- No search goes past the order's budget: a price read from its text stands only where it is lower.
- Two searches spelled alike (case, spacing) are one.

A yes names what it watches: *Watching noon.com for "dimmable floor lamp", up to 199.50 AED, until the order ends.
A product's page may not say how warm its light is: that's yours to judge.*

Following the broker, keeping the answer and sending it, and looking for each order beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty.

---

## 3. Searching

noon is a shop: it lists the best match first, not the newest, and a product stays listed while its price moves.
So a search is read as amazon's is:

- **The twenty best.** noon fills a page of fifty whatever the words, and the further down, the less a product
  fits them. So only the first page is read, with the search's most price asked of noon itself
  (`f[price][max]`), or dearer products would fill it, and the first twenty within that price are taken.
- **Until the order ends.** What an order waits for is often a price, so its searches are run every hour
  (`search_every_minutes`) for as long as its owner keeps it active. Each order's searches are its own and wait for
  no other order's. A run that missed a search or a product is followed by another within seconds, then less and less
  often, up to every ten minutes.
- **News is each order's own.** A product is news to an order once, and again each time it costs at least a
  twentieth less than the order was last told. Prices that rise, or move by a little, are no news.
- **The offer listed is the one told.** A product's sizes are sold apart, often by other sellers and at other
  prices, and noon lists it by one offer of one size. That price is the cheap signal that decides whether the
  product is worth reading. Once read, the price its own answer states for the same offer is what the order is
  told, and has to be within the search and news itself. When that offer is gone since, noon's first one is told.

An order is told of a product only once it holds it. So a delivery that failed is made at the search's next run.
One that was made, though the broker's answer was lost, is found made and not repeated, unless the price moved in
between. An order that ends is dropped at once, whatever is being read for it.

What each order was told lives in memory. After a restart, the slots the order holds keep a product from going to it
twice at the same price; one whose price moved since goes again.

---

## 4. Delivering

A product the search says is news has its own answer read: one that can't be bought now, or whose offer is priced
past the search, is let go. A delivery is a slot with:

- `product.json`, role `record`: its `sku`, `title`, `price` (`amount` and `currency`), `url`, `description`, the
  `details` its answer lists by name, and every photo's address;
- `offer.json`, role `offer`: its price and what its page lists in typed values, by the names every owner knows
  ([offers.md](../../docs/offers.md));
- the first of its photos, four at most, `photo-1.jpg` and on, role `photo`, named for their media type
  (`image/avif` included). One that can't be read is left out.

Its page is opened only when a search shows it for the first time or shows it changed: title, offer, price and address. A product
shown as before is delivered again from what the broker has, and of one that changed only the photos not sent before are
fetched ([how](../../libs/counterparty/README.md#nothing-twice)).

Its envelope's title is the product's title and price, the title cut to the broker's 300 bytes and the price never;
its url is `https://www.noon.com/uae-en/<slug>/<sku>/p/`, and its reference the SKU. The item reserved is the
product at the price told (`noon:<sku>:<price>`).

**The details** are what an owner would judge by, named in words: `Brand`, `Rating` ("4.6 out of 5, 23,504
ratings"), every specification the answer lists (`Colour`, `Base Material`), and what noon says of the offer told:
`Seller`, `Stock`, `Delivery`, `Warranty`. A product sold in variants names the one told, and every one that can be
bought with its price ("Variant": "XXL", "Variants to buy": "XXL for 77 AED; M for 89 AED"), so an owner after a
size sees whether it is there, whichever noon listed. Nothing in the counterparty reads them; the owner does.

**The description** is the answer's own text: the feature bullets, then what the page says about the item, read as
a person reads it.

---

## 5. The client

`site/` is noon.com as the counterparty reads it, behind the `Site` port in `actions/src/site.rs`:

```rust
async fn search(&self, search: &Search) -> Result<Vec<Product>, SiteError>;        // its first page, best first
async fn product(&self, sku: &Sku) -> Result<Option<ProductPage>, SiteError>;      // None when noon has no such
async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
```

The counterparty decides what to ask for and when; the client only fetches and reads answers, and keeps its own pace: two
requests at once at most, half a second apart, for all the orders together
([how](../../libs/counterparty/README.md#asking-a-site-politely)). Photos come from another host and are fetched four at once.
The types it fills in are in `domain/src/product.rs` and `domain/src/price.rs`.

- **Every call ends.** A call holds its place at the site until it does, so the client puts a time limit on each
  (`libs/web`'s client takes one). A call that runs out is `Unread`.
- **A search goes first.** Calls wait their turn, a search before the products other orders wait for, or a new order
  would hear nothing until they are through.
- **`search`** asks `/_svc/catalog/api/v3/u/search?q=<words>&limit=50&page=1&sort[by]=popularity&sort[dir]=desc`,
  under `search.max_price()` when it names one, and reads noon's own JSON. It leaves out products that can't be
  bought now and products with no price, checks every price against the cap, and reads a product listed twice
  once. No results is an empty list.
- **`product`** asks `/_svc/catalog/api/v3/product/<sku>` and reads every offer that can be bought, each with its
  `offer_code`, which is how the one the search listed is found among them. A page with none sells nothing now. A
  page with no title, or an offer with no code or no price, is `Changed`, or a new shape would silence the counterparty
  without an error.
- **A 404 is noon's word only in its own JSON** (`{"userMessage": "Page not found"}`). It says so of a product it
  no longer has, which is `None`, and of a query that names a department ("book"), which is an empty list and a
  warning. An address its catalog no longer answers is a 404 in plain text, and that is `Changed`.
- **A price** is an offer's `sale_price` when it has one, else its price, to the fils. It is
  `Aed::parse("2598.95", "AED")`, from the decimal noon writes, without its commas.
- **`photos`** are whole addresses of the answer's own list, best first: the first four are delivered. noon serves
  them as AVIF or JPEG; the file is named for what it is.
- **One language and one address.** noon prices and lists for a market and an address; the client asks as the
  UAE, in English, every time, or prices would seem to move.
- **`details`** are the page's own (the specifications noon lists by name, in words or as a count, `Brand`, `Rating`) and each offer's
  (`Seller`, `Stock`, `Delivery`, `Warranty`); the domain puts together those of the offer told (§4).
- **`description`** is the answer's own text: the feature bullets, then what it says about the item.

`SiteError::Unread` is an answer that didn't come (network, refusal, a challenge) and is asked for again at the next
run; `SiteError::Changed` is an answer that came but no longer reads as expected. Neither is ever an empty list or a
`None`: those say that noon has nothing.

### 5.1 The road

noon.com sits behind Akamai, in front of its own origin. What passes, measured against the live site:

| Road | noon's UAE pages | its catalog JSON |
|---|---|---|
| curl's own TLS | HTTP/2 reset, then no answer at all | the same |
| a Safari hello | 200, Akamai's behavioral page | 200 |
| a Chrome 124–143 hello | 200, the page | 200 |
| a real Chromium, headless | Akamai's behavioral page | not used |

So the counterparty reads only the JSON, and presents a Chrome: `libs/web`'s `impersonating` road, a `wreq` client whose
TLS hello, HTTP/2 settings and headers are a chosen browser's. The JSON is noon's own catalog, the same answers
its pages are built from: a search's fifty products with prices, stock, rating and images, and a product's title,
description, specifications, photos and every seller's offer.

A soak of 11 orders' searches and their 220 products at the counterparty's own pace, from the UAE, read every one of them, two
a second, and met no challenge. The road is the whole of the counterparty's reading; no HTML page is parsed.

### 5.2 A challenge, and what clears it

A challenge is an answer, not a failure. The client knows four shapes: Akamai's `sec-if-cpt` behavioral page
(marked by `sec-if-cpt-container` or `/ucbpz/`), a `sec-cp-challenge` answer, a captcha page, which names its
picture and the form its answer goes to in `sec-captcha` markup, and a refusal: a 403, or any other page where the
catalog would have answered in JSON.

- **Behavior or a refusal** — the ladder: the client moves to the next browser profile
  (`chrome131 → chrome143 → chrome124 → safari26`) with an empty jar, asks the site's own page for the cookies that page
  mints, and asks again. Eight attempts, then `Unread`.
- **Image** — the picture goes to 2captcha, and the text it answers with goes into the form's own fields.

A browser that gets no answer at all, or an image that can't be solved, makes the call `Unread`, and the next call
asks as the next browser, with an empty jar too. A 429 or a 503 is noon asking for less, so the client slows down and keeps its browser.

Challenges in a row slow every request down, doubling the pause up to a minute, until an answer is read. A
challenge never makes a product gone: it is always `Unread`, and waits for the next run.

**2captcha's key does not clear the behavioral page.** 2captcha has no Akamai task — its own Akamai page says
"currently unavailable" — and no captcha service reads a press-and-hold page. The profile ladder does. The key is
for the image captcha noon may show instead, and it is a config value: without one, an image challenge is `Unread`
too.

The jar lives in `data/noon-cookies.json` (in a container, the volume). noon's answers mint it, and every call after them
carries what is in it, each cookie until the end noon gave it.

**A cookie past its end shuts the counterparty out.** Akamai's `ak_bmsc` lives two hours. Sent after that, it has the
connection reset (`http2 error: stream error received`) whichever browser asks, and since nothing is answered, nothing
replaces it. So a cookie that has run out isn't sent, and a browser and its cookies are one thing, a `Visitor`: the next
browser gets none of those of the one before, and an answer that comes late leaves its cookies with the browser that
asked. Calls turned away together change the browser once.

**A proxy**, `proxy` in the config, is the lever for a network noon won't take at all: a container's address may
be one Akamai tarpits, and no browser profile helps there.

---

## 6. Running it

Its client `noon` in `infra/clients.toml`, and its settings in `counterparties/noon/noon.toml`, copied from
`noon.example.toml`: the model key is the only one it needs.

```
cargo run -p noon
docker compose -f infra/compose.yaml up -d --build noon
```

It keeps its answers in its own SQLite file, `data/noon.db` (in a container, the volume `scavenger_noon`): an
order is read once, however often it is offered. The model's answers are kept there too, by model and prompt, so a
schedule's next run of the same content costs no model call (see `Remembering` in the CarSwitch README).

---

## 7. Layout

```
domain/   pure: prices to the fils, products and their pages, searches, the reading and the answer made of it,
          what an order was told
actions/  one file per action, over the ports: the site, the order reader
site/     the client: noon's catalog answers read into the domain, the browser profiles it presents, the
          challenge ladder and the solver
reader/   Claude: the order reader, its instructions and schema
store/    sqlx SQLite: the answers
app/      the binary: config, the daemon
```

`domain` ← `actions` ← `site` / `reader` / `store` ← `app`; `libs/counterparty` (its `taking` half: every order
answered and looked for on its own) and `libs/counterparty-domain` (the answer every counterparty gives) are shared.
`scripts/check-architecture.sh` keeps the arrows pointing this way.

**actions**

```
orders/judge_order.rs          an order read into searches, within its budget: what libs/counterparty keeps and sends
searches/run_searches.rs       an order's searches run, and what is news to it handed over: the counterparty's look
deliveries/deliver_product.rs  its answer read, and its record and photos handed over
```

---

## 8. Limits

- How well a product fits is noon's ranking to say: the counterparty checks only its price.
- What noon lists past a search's twenty best within its price isn't seen.
- A size that sells out or comes back isn't news: only the product is, and its price.
- A drop that appears only on a product's answer, while its search line stays put, isn't seen until the search
  moves: the search's price is the cheap signal that decides whether the product is read.
- Between two runs, a price that fell and rose again isn't seen either.
- A price is the offer's: delivery fees, coupons and bank offers are whatever the answer says in words, and of the
  sellers of one size only noon's first is named, or the one listed.
- noon is read at one pace for all the orders together, two products a second: an order's twenty take some ten seconds
  alone, and thirty when three are looked for at once.
