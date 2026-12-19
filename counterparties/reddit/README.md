# Reddit counterparty

Tells what is said about a thing, or a kind of thing, in Reddit threads when an order asks for a report
([report-orders.md](../../docs/report-orders.md)): what owners found after months, what broke, what it costs to keep,
what people in a city went through. It answers the same orders as the [open web](../openweb/README.md) and
[YouTube](../youtube/README.md) counterparties, beside them, so an order gets a report from each, and finds nothing to
buy.

```
 broker log ──follow──► a report order is offered ──read by its fields──► no, with a reason
                                                                    └──► yes
                                                                          │
 the model ◄── the thing and its questions ◄──────────────────────────────┘
     │
     └──► up to two searches more ──► Reddit's API, three searches at once
                                          │
              six threads at most ◄───────┘
                    │
                    └──► the post and its top replies ──► the model ──► claims at the message they are said in ──► report.json
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `reddit`,
and registers to take orders. Following the broker, answering, and seeing each order through beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty. What a report order asks,
what is searched for, and what its report holds are [`libs/counterparty-domain`](../../libs/counterparty-domain/src/report.rs)'s,
shared with the other counterparties that write reports.

---

## 1. Answering an order

A report order is read by its fields, without a model, by the judge every counterparty that writes reports shares
(`counterparty::taking::judge_report_order`): a no when it has no `want`, no questions, or more than six, and an order
for anything else is a no unread. The counterparty keeps nothing and has no database: what an order is answered is
worked out again after a restart, and its report is reserved under an id made from the order and the counterparty, so
a second is never posted.

## 2. The report

1. **The searches.** The thing is searched for by its name as the order gives it, whatever the model writes. The model
   adds up to two searches for what that one would miss: a known fault, how it holds up after a year, a recall, a
   comparison the questions ask for, or a place, as `subreddit:dubai` before the words. Three at most, none twice
   (`counterparty_domain::report::Searches`).
2. **The threads.** Each search shows 25, by relevance, of all time. The first of each search goes before the second
   of any, none twice, and six at most are read. A thread with fewer than three replies is only a question, and one
   for adults is passed over (`reddit_domain::shortlist`).
3. **The messages.** A thread is read as its post, then its top hundred replies as Reddit ranks them, five deep, each
   after the message it answers. A reply deleted or removed, and the AutoModerator's, say nothing and are left out.
   Each message is one line, and a thread is read up to about three thousand words (`reddit_domain::thread`).
4. **The claims.** The model answers each question under its number with claims, each beginning with the thread's
   number and the message's, the post being the first. **A claim stands only on a message read**
   (`reddit_domain::read`), and its `url` opens that message: `https://www.reddit.com/r/…/comments/…/…/c1/`. Its `when`
   is the month the message was posted, from Reddit, not from the model. The model says who speaks, as they say it of
   themselves, with the community, so a reader can weigh it.

**Failing.** A search or a thread that fails is passed over and logged. When every search fails, or every thread read,
Reddit is turning the counterparty away, and the look is tried again after 5 s, then 15 s, and so on, until the order
ends. Searches that find no thread to read make a report with nothing under each question: that nothing was found is an
answer too.

## 3. Crates

```
domain/    pure: thread ids, threads and their messages, which threads to read, which claims stand on them
actions/   write an order's report once; the ports to Reddit and to the model
api/       Reddit's API as an app reading on nobody's behalf: its token, a search's threads, a thread's messages
model/     the model and its two instructions: what to search for, and what the threads say
app/       the binary: config, wiring
```

The app asks Reddit for a token with its id and secret (`grant_type=client_credentials`), keeps it until a minute
before it ends, and asks for another then: Reddit gives an app reading on nobody's behalf no refresh. A token refused
mid-way is dropped and asked for again on the next request. Reddit allows an app about a hundred requests a minute; an
order takes ten or so, four at a time for all orders together. Every request names the app and the account that made
it, `server:scavenger:0.1.0 (by /u/…)`, as Reddit asks.

## 4. Running it

Reddit answers nothing without OAuth. Make a **script** app at https://www.reddit.com/prefs/apps while signed in to the
account it will be named by; Reddit may ask for its API access to be approved first. Copy `reddit.example.toml` to
`reddit.toml` and fill it in: a Claude API key, the app's id (the line under its name), its secret, and the account's
name. Add a counterparty `reddit` to `infra/clients.toml` and restart the broker.

```
cargo run -p reddit
docker compose -f infra/compose.yaml up -d --build reddit
```

A wrong id or secret stops nothing: each look says `Reddit: the app's id and secret are refused, 401` in the log and is
tried again, so a corrected `reddit.toml` and a restart are enough.
