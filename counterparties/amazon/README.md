# Amazon counterparty

Finds what an order asks for on [amazon.ae](https://www.amazon.ae), Amazon's shop in the UAE. An LLM reads each
order it is offered into the searches a person would type into Amazon's search box. Those are run as the order is
answered yes, then again every hour until it ends, and the order is handed each product that is new to it or
clearly cheaper than it was told. With no order to serve, the counterparty makes no request at all.

```
 broker log ──follow──► an order is offered ──read (LLM), decide (rules)──► no, with a reason
                                                                      └──► yes: its searches, until it ends
                                                                                 │
 amazon.ae ◄── each search's first page, every hour ◄────────────────────────────┘
       │
       └──► what is news to an order: new, or a twentieth cheaper ──► its page ──► slots
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client
`amazon`, and registers to take orders.

**The client is written**: `site/` reads Amazon's search and product answers over plain HTTP (§5).

---

## 1. Scope

**Serves:** what Amazon.ae sells, priced in AED: new things of nearly every kind, electronics sold renewed, and the
returned things it sells as used.

**Doesn't:**
- what Amazon doesn't sell: cars, homes, rentals, services;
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
- No searches, or a search with no words, is a no: it would find anything Amazon sells.
- No search goes past the order's budget: a price read from its text stands only where it is lower.
- Two searches spelled alike (case, spacing) are one.

A yes names what it watches: *Watching Amazon.ae for "dimmable floor lamp", up to 199.50 AED, until the order ends.
A product's page may not say how warm its light is: that's yours to judge.*

Following the broker, keeping the answer and sending it, and looking for each order beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty.

---

## 3. Searching

Amazon is a shop: it lists the best match first, not the newest, and a product stays listed while its price moves.
So a search is read differently from a classifieds site's:

- **One page.** Further pages fit the words less and less, so only the first is read, with the search's most price
  asked of Amazon itself, or dearer products would fill it.
- **Its best twenty.** Of that page, only the first twenty products within the search's price are taken. Amazon ranks
  them by fit, and each one costs a page read here and a judgment at the owner.
- **Until the order ends.** What an order waits for is often a price, so its searches are run every hour
  (`search_every_minutes`) for as long as its owner keeps it active. Each order's searches are its own and wait for
  no other order's. A run that missed a search or a product is followed by another within seconds, then less and less
  often, up to every ten minutes.
- **News is each order's own.** A product is news to an order once, and again each time it costs at least a
  twentieth less than the order was last told. Prices that rise, or move by a little, are no news.
- **The page's price is the one told.** The list's price only says whether the page is worth reading. The page's
  then has to be within the search and news itself, since the two can differ.

An order is told of a product only once it holds it. So a delivery that failed is made at the search's next run, and
so is one whose page said the product couldn't be bought, once it can be. One that was made, though the broker's
answer was lost, is found made and not repeated, unless the price moved in between. An order that ends is dropped at
once, whatever is being read for it.

What each order was told lives in memory. After a restart, the slots the order holds keep a product from going to it
twice at the same price; one whose price moved since goes again.

---

## 4. Delivering

A product the search says is news has its own page read: one that can't be bought now, or is priced past the
search, is let go. A delivery is a slot with:

- `product.json`, role `record`: its `asin`, `title`, `price` (`amount` and `currency`), `url`, `description`, the
  `details` its page lists by name, and every photo's address;
- `offer.json`, role `offer`: its price and what its page lists in typed values, by the names every owner knows
  ([offers.md](../../docs/offers.md));
- the first of its photos, four at most, `photo-1.jpg` and on, role `photo`. One that can't be read is left out.

Its page is opened only when a search shows it for the first time or shows it changed: title and price. A product
shown as before is delivered again from what the broker has, and of one that changed only the photos not sent before are
fetched ([how](../../libs/counterparty/README.md#nothing-twice)).

Its envelope's title is the product's title and price, the title cut to the broker's 300 bytes and the price never;
its url is `https://www.amazon.ae/dp/<asin>`, and its reference the ASIN. The item reserved is the product at the
price its page states (`amazon:<asin>:<price>`).

---

## 5. The client

`site/` is amazon.ae as the counterparty reads it, behind the `Site` port in `actions/src/site.rs`:

```rust
async fn search(&self, search: &Search) -> Result<Vec<Product>, SiteError>;        // its first page, best first
async fn product(&self, asin: &Asin) -> Result<Option<ProductPage>, SiteError>;    // None when it can't be bought
async fn photo(&self, url: &str) -> Result<Photo, SiteError>;
```

The counterparty decides what to ask for and when; the client only fetches and reads answers, and keeps its own pace: four
requests at once at most, half a second apart, for all the orders together
([how](../../libs/counterparty/README.md#asking-a-site-politely)). Photos come from another host and are fetched eight at once.
The types it fills in are in `domain/src/product.rs` and `domain/src/price.rs`.

- **Every call ends.** A call holds its place at the site until it does, so the client puts a time limit on every
  request (`libs/web`'s `Client` takes one). A call that runs out is `Unread`.
- **`search`** asks Amazon for `search.words()` under `search.max_price()`, and answers in Amazon's own order. It
  leaves out sponsored results, what Amazon offers when nothing matches, and products with no price. No results is an
  empty list. The most price can have fils: where Amazon takes whole dirhams, round it up, since the counterparty checks
  every price itself and rounding down would lose products.
- **`product`** is the page of that ASIN, with the price it is sold at now. `None` is what Amazon itself says: the
  page is gone, the product can't be bought now, or Amazon shows another ASIN's page in its place, such as its first
  variation's. The counterparty can't tell that last one: it would deliver the other product under this one's address. A
  page with no price that doesn't say the product is unavailable is `Changed`, or a new layout would silence the
  counterparty without an error.
- **A price** is what the main offer costs, on a search's card as on the page: not "from", another seller's or a
  monthly one. It is `Aed::new(1299, 0)`, or `Aed::parse("1299.00", "AED")` for text, without the commas Amazon
  writes.
- **`photos`** are whole addresses of the full-size photos, best first: the first four are delivered.
- **One language and one address.** What Amazon offers, and for how much, can depend on where it delivers. The client
  asks in English, for an address in Dubai, every time, or prices would seem to move.
- **`details`** are what an owner would judge by, named in words: what the page's tables list (`Brand`, `Colour`),
  and what it says of the offer: `Condition`, `Sold by`, `Delivery`, `Stock`, `Rating` ("4.6 out of 5, 1,204
  ratings"). Nothing in the counterparty reads them; the owner does.
- **`description`** is the page's own text: what it says about the item, then its description.

`SiteError::Unread` is an answer that didn't come (network, refusal, a challenge) and is asked for again at the next
run; `SiteError::Changed` is an answer that came but no longer reads as expected. Neither is ever an empty list or a
`None`: those say that Amazon has nothing.

The client is plain HTTP, with no browser: it keeps Amazon's cookies in `data/amazon-cookies.json`, seeds the
homepage when Amazon blocks a request, and solves Amazon's two local challenges itself: the Akamai proof-of-work
and the “continue shopping” form. A 2captcha key, if one is configured, answers the image captcha
Amazon sometimes shows instead. With an empty jar the first search can take minutes, and can fail; with a kept one a
page takes a second or two.

**`search`** asks `https://www.amazon.ae/s?k=<words>&rh=p_36:-<max fils>` and reads the first page in Amazon's
order. It leaves out sponsored results and cards with no price, and checks every price against the cap. It answers
an empty list only when the page says "No results for"; a page that lists nothing and doesn't say so is `Changed`.

**`product`** reads the page as it is shown. The price is the one marked as paid for the main offer
(`priceToPay`): beside it the page states the list price, the price of a unit and other offers', each marked up
alike. The photos are the gallery's own list, each at its largest. It answers `None` for a page that is gone, one
for another ASIN, or one that says the product is unavailable or out of stock; a page with no title or no price,
and no such words, is `Changed`.

`libs/web` gives the client its plain `Road`/`Files`, `Session` and `Limiter`; CarSwitch's Chromium is not used.

---

## 6. Running it

Its client `amazon` in `infra/clients.toml`, and its settings in `counterparties/amazon/amazon.toml`, copied from
`amazon.example.toml`: the model key is the only one it needs. The cookie jar is kept in `data/amazon-cookies.json`;
`solver_key` is optional and only for the captcha variants that need it.

```
cargo run -p amazon
docker compose -f infra/compose.yaml up -d --build amazon
```

It keeps its answers in its own SQLite file, `data/amazon.db` (in a container, the volume `scavenger_amazon`): an
order is read once, however often it is offered. The model's answers are kept there too, by model and prompt, so a
schedule's next run of the same content costs no model call (see `Remembering` in the CarSwitch README).

---

## 7. Layout

```
domain/   pure: prices to the fils, products and their pages, searches, the reading and the answer made of it,
          what an order was told
actions/  one file per action, over the ports: the site, the order reader
site/     the client: amazon.ae's search and product answers, read into the domain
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
deliveries/deliver_product.rs  its page read, and its record and photos handed over
```

---

## 8. Limits

- How well a product fits is Amazon's ranking to say: the counterparty checks only its price.
- What Amazon lists past a search's first page isn't seen, nor what it ranks after the twenty best within the
  search's price, until it ranks higher.
- A drop that appears only on a product's page, while its search snippet stays put, isn't seen until the snippet
  moves: the search's price is the cheap signal that decides whether the page is read.
- Between two runs, a price that fell and rose again isn't seen either.
- A price is the product's alone: delivery fees, coupons and Prime prices are whatever its page says in words.
- Amazon is read at one pace for all the orders together, about two products a second: an order's twenty take some ten
  seconds alone, and thirty when three are looked for at once.
