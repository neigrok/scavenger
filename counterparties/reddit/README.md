# Reddit counterparty

Tells what is said about a thing, or a kind of thing, in Reddit threads when an order asks for a report
([report-orders.md](../../docs/report-orders.md)): what owners found after months, what broke, what it costs to keep,
what people in a city went through. It answers the same orders as the [open web](../openweb/README.md) and
[YouTube](../youtube/README.md) counterparties, beside them, so an order gets a report from each, and finds nothing to
buy.

Reddit is read in two archives that keep it as it is posted, free and without an account:
[Arctic Shift](https://arctic-shift.photon-reddit.com) first, and [PullPush](https://pullpush.io) when Arctic Shift
can't answer. Reddit's own API answers nothing without an app it approved.

```
 broker log ──follow──► a report order is offered ──read by its fields──► no, with a reason
                                                                    └──► yes
                                                                          │
 the model ◄── the thing and its questions ◄──────────────────────────────┘
     │
     └──► up to three short searches ──► Arctic Shift, or PullPush ──► every post with the words, newest first
                                                                            │
       replies counted again on Arctic Shift ◄──────────────────────────────┘
                    │
                    └──► eight threads at most, by title and replies ──► the post and its best replies
                                                                              │
     report.json ◄── claims at the message they are said in ◄── the model ◄───┘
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

1. **The searches.** The archives find only posts that hold every word, so the model writes up to three searches of two
   or three words, as people title a post: the thing's plainest name, then what the questions call for, such as a
   fault, a cost, or a place, as `corolla dubai` or `subreddit:dubai corolla`. The order's own name is searched only
   when the model writes nothing: "Toyota Corolla 2016 (used, in the UAE)" is in no title
   (`counterparty_domain::report::Searches::written`, `reddit_domain::search::Query`).
2. **The threads.** Each search brings up to a hundred posts, newest first. The archives count a post's replies when
   they keep it, mostly before anybody replied, so all of them are counted again on Arctic Shift in one request. A post
   is worth reading when its title holds a word of the search and it has three replies or more; those go best first,
   by the words their titles share, then by replies, and none for adults. The best of each search goes before the
   second best of any, none twice, eight at most (`reddit_domain::search`).
3. **The messages.** A thread is read as its post, then its replies, each after the message it answers, the most
   upvoted first. A reply deleted or removed, and the AutoModerator's, say nothing and are left out, and their replies
   take their place. Each message is one line, and a thread is read up to about three thousand words
   (`reddit_domain::thread`). Threads with three replies or more are read, six at most (`reddit_domain::read`).
4. **The claims.** The model is shown the threads, then the questions, and answers each under its number with claims,
   each beginning with the thread's number and the message's, the post being the first. **A claim stands only on a
   message read** (`reddit_domain::read`), and its `url` opens that message:
   `https://www.reddit.com/r/…/comments/…/…/c1/`. Its `when` is the month the message was posted, from the archive, not
   from the model. The model says who speaks, as they say it of themselves, with the community, so a reader can weigh
   it.

**Failing.** A search or a thread that fails is passed over and logged; replies not counted again leave the archive's
counts. When every search fails, or every thread read, both archives are turning the counterparty away, and the look is
tried again after 5 s, then 15 s, and so on, until the order ends. Searches that find no thread to read make a report
with nothing under each question: that nothing was found is an answer too.

## 3. Crates

```
domain/    pure: thread ids, threads and their messages, searches and which threads to read, which claims stand on them
actions/   write an order's report once; the ports to Reddit and to the model
archives/  Arctic Shift, PullPush, and the one asked when the other fails
model/     the model and its two instructions: what to search for, and what the threads say
app/       the binary: config, wiring
```

**Arctic Shift** searches words only within a subreddit, reads a thread's comments as a tree in a second or two, and
counts the replies of up to five hundred posts in one request. Under load it answers `422 Timeout. Maybe slow down a
bit`. **PullPush** searches words across all of Reddit in fifteen to thirty seconds, keeps counts as they were when it
archived a post, and its comment reads time out often. So a search without a subreddit goes to PullPush, everything
else to Arctic Shift first, and each archive is asked at its own pace for all orders together: Arctic Shift one request
at a time, PullPush two, half a second apart, and slower while either pushes back (`web::limiter`). An order takes about
a minute.

## 4. Running it

No Reddit account or app is needed. Copy `reddit.example.toml` to `reddit.toml` and put a Claude API key in it; the
archives' addresses are set there too, should either move. Add a counterparty `reddit` to `infra/clients.toml` and
restart the broker.

```
cargo run -p reddit
docker compose -f infra/compose.yaml up -d --build reddit
```

Both archives are kept by volunteers and promise no uptime. When both are down, each look says what each answered in
the log, as `Reddit: Arctic Shift answered 422: Timeout. Maybe slow down a bit, then PullPush gave no answer: timeout`,
and is tried again.
