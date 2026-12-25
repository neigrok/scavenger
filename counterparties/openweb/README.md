# Open web counterparty

Tells what is known about a thing, or a kind of thing, when an order asks for a report
([report-orders.md](../../docs/report-orders.md)): what owners complain of, what tests found, what was recalled. It
finds nothing to buy: the other counterparties do.

```
 broker log ──follow──► a report order is offered ──read by its fields──► no, with a reason
                                                                    └──► yes
                                                                          │
 the open web ◄── up to five searches at once (Sonnet 5.6) ◄──────────────┘
       │
       └──► claims ──► those on pages the searches brought ──► report.json ──► the order's one slot
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `openweb`,
and registers to take orders. Following the broker, answering, and seeing each order through beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty.

---

## 1. Answering an order

A report order says what to look up and what to ask in fields of their own, so it is read without a model, by the judge
every counterparty that writes reports shares (`counterparty::taking::judge_report_order`), and its answer is worked
out again after a restart rather than kept: the counterparty keeps nothing at all, and has no database.

It is a no when it has no `want`, no questions, or more than six. An order for things on offer or for a market is a no,
unread.

## 2. The report

One call to the model does it all: Claude searches with the web search tool of its own API, which runs on Anthropic's
side, reads what comes back, and answers each question with claims in a fixed form. Nothing is fetched from this
machine.

- **Every question has its place in the form**, under its number, so an answer can't be missed or stand under another's
  question. And each claim begins with its page: written last and as free text, the address was left empty in more than
  half of the reports, and the claims were lost with it.
- **A claim stands only on a page a search brought.** The API tells which pages those were, and a claim that cites any
  other address is dropped, since it was remembered or made up (`openweb_domain::pages`). Only `https://`, `www.` and
  the last `/` may differ, and the claim then has the address as the search gave it.
- **Four claims a question at most**, the weightiest first, as the model ranks them by
  [its instructions](researcher/src/instructions.md): a recall before many owners, many owners before one.
- **No claim is an answer too.** The question stands in the report with nothing under it, and no `in_short` either, since
  there is nothing for one to rest on.
- **Searches that all failed make no report, and neither does an answer with no search behind it, or one that breaks
  off.** A model held to a schema sometimes fills it at once, without searching, and its empty questions would read as
  nothing being known. Once in a few dozen times the
  model stops after its first claim: the rest is empty, as if nothing were known. It then hasn't said what the claim
  comes to either, which is how such a one is told. The look is tried again after 5 s, then 15 s, and so on, until the
  order ends.

A report took 14 to 20 seconds and 3 or 4 searches in December 2026, for about 0.10 USD: 0.01 a search, the rest for the
pages read.

The search can't be told it is in the UAE, as the API takes no such country. An order whose questions depend on the place
says so in them.

## 3. Crates

```
domain/       pure: which claims stand on the pages the searches brought; the inquiry and the report are
              libs/counterparty-domain's, shared with the YouTube and Reddit counterparties
actions/      write an order's report once
researcher/   the model and its instructions
app/          the binary: config, wiring
```

## 4. Running it

Copy `openweb.example.toml` to `openweb.toml` and put a Claude API key in it. The key's organization has to allow web
search, which its admin sets in the Claude Console. Add a counterparty `openweb` to `infra/clients.toml` and restart the broker.

```
cargo run -p openweb
docker compose -f infra/compose.yaml up -d --build openweb
```
