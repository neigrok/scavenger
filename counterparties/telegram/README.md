# Telegram counterparty

Watches Telegram flea-market chats, such as [@baraholkadubae](https://t.me/baraholkadubae), and finds in them
what the broker's orders ask for. It runs for good: it stays in the chats, mirrors every message into its
own database, reads each new post for what it sells, answers each order, and hands the order every post that
fits it. A market order ([market-orders.md](../../docs/market-orders.md)) is told, once, what all such posts ask.

```
Telegram chats ──MTProto, one account──► mirror (SQLite + FTS5) ──► reader (Haiku) ──► ads
broker ──orders──► reader (Opus) ──► answer + query ──► ads that fit ──► findings ──► broker
operator ◄──── bot ────► sign-in, alerts, /status, /search
```

## 1. Scope

- **Chats**: public groups and channels, named by `@username` in `telegram.toml`. The account joins each one,
  so its posts reach the counterparty as they are written.
- **Orders**: things people sell to each other in the chats' region, used or new: furniture, a stroller, a
  phone. A service, a rental, a flat or a thing elsewhere is answered no.
- **Findings**: a post as it was written, its text and its album's photos, never a summary of it.

## 2. Words

- **Chat**: a public group or channel the counterparty watches. Its **history** is *walking* while the counterparty still
  pages back through its past, *complete* once its first post is mirrored.
- **Post**: one message in a chat, numbered as Telegram numbers them. Every message is mirrored, a service one
  ("X joined") too, so the numbers stay whole; a deleted post stays, marked deleted.
- **Revision**: when a post's text was last set, its posting or its last edit. An edit is a new revision, and
  is read again.
- **Ad**: what the reader understood one revision of a post to offer: its **kind** (`sale`, `wanted`,
  `other`) and the **items** it sells, each with an English title, a category, the words a buyer would
  search it by, and its price when the post says one.
- **Category**: one of 22 coarse slugs (`furniture`, `baby-kids` …). Posts and orders are read into the same
  ones, so they meet on them.
- **Query**: what a yes is matched with: categories, phrases of which an item must say one, and a top price.
  An order is asked either for the **posts** that fit its query, or for their **market**.
- **Horizon**: how far back an order looks, 10 days by default.
- **Reach**: how far back a market looks, 90 days by default. Posts within the longer of the two are read; older
  ones are mirrored, but never read or delivered.
- **Operator**: the person running the counterparty, who hears from it, and answers it, through the bot.

## 3. The account

A public group has no web preview, and the Bot API reads a group only when the bot is an admin in it. So
the counterparty signs in as a person's account over MTProto, through
[grammers](https://codeberg.org/Lonami/grammers). One application is needed, from
[my.telegram.org](https://my.telegram.org): its `api_id` and `api_hash`.

**Signing in goes through the bot.** When the session is signed out, the bot asks the operator how:

- `qr`: the bot sends a code to scan in Telegram on a phone already signed in, **Settings → Devices → Link
  Desktop Device**. An unscanned code is replaced when it expires, five times, and then the bot asks again.
- `phone`: the bot asks for the number, Telegram sends the account a code, and the bot asks for it. **Send it
  with spaces between the digits**, like `1 2 3 4 5`: Telegram voids a login code it sees sent on through
  Telegram as it came.

A two-step verification password is asked for next when the account has one. The bot deletes the code and
the password from the chat as soon as it reads them. A wrong one is asked again; a signed-out account found
on a later catch-up is signed in again the same way. The bot then says which account signed in.

**Signing out** is `/sign_out` to the bot. The counterparty signs the account out at Telegram, so its session leaves
the account's devices, and empties `data/telegram.session`; then it asks how to sign in again, with that
account or another. The account stays in the chats it joined: leaving them is the operator's call, since it
may have been in them before. The mirror and the chats' progress don't depend on the account, and carry on.

**The session file is the account**, not a cache: anyone with it is that account until it is signed out. It
lives in `data/telegram.session`, its own SQLite file, apart from the mirror, mode 600. The bot's token and
the model key are the next secrets, in the same git-ignored `telegram.toml`. The broker's token is in
`infra/clients.toml`, like every other client's.

## 4. The mirror

```
live updates ─┐
catch-up ─────┼─► posts ─► data/telegram.db
walk back ────┘
```

- **Live**: every new, edited or deleted message in a watched chat arrives from Telegram as it happens and is
  mirrored at once. Telegram's updates in other chats, private ones included, are passed over. A chat whose
  admins let members in gets a join request instead; until one of them approves it, the chat's history is
  still read, but nothing comes live, so its posts arrive with the catch-up. The bot says which chats wait.
- **Catch-up**, every five minutes and at start: each chat is paged newest first down to its newest mirrored
  post, so what the updates missed while the counterparty was away is mirrored too.
- **Walk back**, a page of 100 every five seconds: each chat's past, older than its oldest mirrored post,
  until its first post. Then its history is complete, and stays so across restarts.

A post keeps its number, time, sender, text, the post it replies to, where it was forwarded from, when it was
edited, its media kind, the album it belongs to, and when it was deleted. Photos stay at Telegram and are
fetched when a post is delivered.

## 5. Reading posts

Every 20 seconds, beside the mirror and the orders, the counterparty reads, in batches of 25, the posts within reach
whose latest revision has no ad yet, newest first: what was just posted is read at once, however far back the
reading still has to go. A post with no text (an album's other photos, a service message) is not read. The first
start with a longer reach reads the posts back to it once: 90 days of @baraholkadubae are about 12,000 posts, two
hours and $2.

The reader is Claude Haiku 5.5 at low effort, given the posts as JSON and the categories as its reference,
and answering with a schema: for each post its kind and its items. The answer is a proposal, taken item by
item: an unknown category becomes `other`, a price in no currency is left out, and a post the model passed
over is kept as offering nothing, so it isn't read again until it is edited. About $0.15 per 1,000 posts.

## 6. Following the broker

Following the broker, answering each order and looking for it beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty. Telegram brings its judging, `JudgeOrder`,
its look, `LookForOrder` (through the posts, or for a market), and the table its answers are kept in. Its order reader reads through `Remembering`, so a schedule's next run of the same content costs no model
call (see `Remembering` in the CarSwitch README).

## 7. Answering an order

```
order ─► reader (Opus 5.6) ─► reading ─► rules ─► answer (+ query) ─► kept ─► sent
```

The reader proposes `search` (categories, phrases, a top price, caveats) or `unservable` (with a reason).
The domain decides:

- `unservable` is a no, with the reader's reason.
- A search in no category, or one with no phrases in `other`, would match nothing or anything: a no.
- The order's own budget stands over a price read from its text. A budget that can't be read is a no that
  quotes it, given before the order is read: an order never changes, so its budget never becomes readable.

A yes names what it watches: *Watching @baraholkadubae for "stroller" or "pram" in baby kids, up to 600 AED.
A post may not say the colour: that's yours to judge.*

A market order is read by the same reader into the same query, with no price: a market is of whatever the posts
ask. Its caveats are what the posts can't be checked for, and are told with the market: *Telling the market of
"stroller" or "pram" in baby kids on @baraholkadubae. Not checked: the colour.*

The answer is kept before it is sent, and a kept answer is sent again as kept, never read again: an answer is
final at the broker.

## 8. Matching and delivering

An item fits a query when it is in one of its categories, says one of its phrases (words in a row, a plural
saying its singular), and costs no more than its top price. A post with no price, or a price in another
currency, fits: that is the owner's to judge. Only a `sale` is delivered.

A yes is handed every post within the horizon that fits at once, and every post read later that fits: each batch read is
news to every open order, which then looks through the horizon again. A delivery reserves a slot with an id derived from the order and `telegram:{chat}:{post}:{prices}`, so a post is
delivered once, and again only when an edit changes its price. It carries:

| file | role |
|---|---|
| `message.txt` | `message`: the post's text as written |
| `offer.json` | `offer`: the price of the one thing it offers, and when it was posted ([offers.md](../../docs/offers.md)) |
| `photo-1.jpg` … | `photo`: the photos of its album |

A post that wasn't edited since it was delivered is delivered to the next order from what the broker has, its photos not
fetched again ([how](../../libs/counterparty/README.md#nothing-twice)).

and the envelope's title (`Grey corner sofa, 500 AED`), its link (`https://t.me/baraholkadubae/20`) and its
reference (`baraholkadubae/20`). A deleted post, or an order that ended meanwhile, is not delivered.

## 9. A market

A market order's look takes every ad read within reach that its query takes, as §8 matches them but at any price:
a line for each item with a price, in its seller's words, and its post's date and link. An item with no price, or
one in another currency, is counted and has no line; a deleted post is left out. Every line has the post's own
text, so none is short for want of opening it.

Its header says what the query was, which chats, and since when posts were read: the oldest ad within reach, so
while the reading still goes back it says how far it got. The market is one finding, reserved under the name
`market` alone, with `market.txt` and `listings.jsonl` written by `counterparty_domain::market` as every counterparty writes
them. Then the order is done with: it is told once.

## 10. The operator

The counterparty reaches the operator through maintenance ([maintenance/README.md](../../maintenance/README.md)),
which keeps the operator's chat with the maintenance bot, at `maintenance` or `MAINTENANCE_URL`
(`http://127.0.0.1:7702`). It shows maintenance its broker token. Through it, it tells the operator when it stops
or fails, asks for the sign-in, and names three commands, which maintenance brings it:

- `/status`: the account signed in, each chat's mirrored posts and history, and the orders answered yes.
- `/search <words>`: the newest posts that say all the words, with their links.
- `/sign_out`: the account signs out, and the operator is asked how to sign in again (§3).

The client is `libs/operator`, the one every service reaches maintenance with.

## 11. Running it

```
cp counterparties/telegram/telegram.example.toml counterparties/telegram/telegram.toml   # then fill it in
cargo run -p telegram
```

The broker needs a `[[client]]` with id `telegram` in `infra/clients.toml`, and a restart
to read it; the counterparty reads its token from there. Its keys live in `telegram.toml` only. In a container,
`TELEGRAM_SESSION`, `TELEGRAM_DATABASE`, `BROKER_URL` and `BROKER_CLIENTS` say where things are, and
`TELEGRAM_CONFIG` names another file. `docker compose -f infra/compose.yaml up -d` runs it with everything
else ([infra/RUNBOOK.md](../../infra/RUNBOOK.md)): its mirror and session then live in the volume
`scavenger_telegram`.

```
cargo run -p telegram -- search 'диван'
```

prints the newest mirrored posts that say the words, with their links. `sqlite3 data/telegram.db` answers
anything else: `posts` (one row per message, its text indexed in `posts_fts`), `ads`, `answers`, `chats`.

## 12. When things go wrong

- **Telegram unreachable**: grammers reconnects; a failed catch-up or walk is tried again on its next tick,
  and the live updates, when they stop, are covered by the catch-up.
- **Signed out**: found on a catch-up, and signed in again through the bot.
- **The model unavailable**: the posts stay unread and are read on a later tick; an order stays unanswered
  and is tried again, within seconds at first, then up to every ten minutes, while it is active.
- **The broker unreachable**: the log is polled again after five seconds.
- **The counterparty stops**: the bot says why.

## 13. Layout

```
domain/   pure: chats, posts, ads, categories, money, readings, queries and markets, answers, deliveries, sign-in answers
actions/  one file per action, over the ports: telegram (the account), repositories, readers
account/  grammers: the session, signing in, chats, pages of history, photos, live updates
reader/   Claude: the post reader and the order reader, their instructions and schemas
store/    sqlx SQLite: chats, posts with their full-text index, ads, answers; one repository per table
app/      the binary: config, the mirror's loop with its operator, the daemon, search
```

`domain` ← `actions` ← `account` / `reader` / `store` ← `app`; `libs/counterparty` (its `taking` half) and
`libs/operator` (the bot, on `libs/telegram-bot`) are shared. `scripts/check-architecture.sh` keeps the arrows pointing this way.
