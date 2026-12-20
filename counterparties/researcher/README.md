# Researcher counterparty

Answers research orders ([research-orders.md](../../docs/research-orders.md)): someone said what matters to them and
named no thing, and it finds out which things would do, from what owners, tests and the market say. It searches nothing
itself. What it needs to know it asks of the other counterparties, as orders of its own at the broker.

```
 broker log ──follow──► a research order is offered ──read by its fields──► no, with a reason
                                                                     └──► yes
                                                                           │
          ┌──────────────────────────── a round (Opus 5.5) ◄───────────────┘
          │                                   ▲
          ├──► more to know ──► report and market orders that serve it ──► their findings
          │
          └──► a conclusion ──► research.json ──► the order's one slot
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `researcher`,
and registers to take orders. Following the broker, answering, and seeing each order through beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty, and so is placing orders.

---

## 1. Answering an order

A research order says what it is after in fields of its own, so it is read without a model, and its answer is worked out
again after a restart rather than kept: the counterparty has no database. It is a no when it has no `want`. An order for
things on offer, a market or a report is a no, unread.

## 2. Rounds

A round is one call to Opus 5.5 at high effort, with [its instructions](model/src/research.md) and the order content
reference. It reads the brief, the needs and the notes, what was asked so far, every claim of every report by its
number, and every market's text. A round before the last only asks, and the last only concludes
(`domain/src/rounds.rs`): each is held to its own schema, since the two in one are more than the API compiles.

- **Asking for more** is questions for the web and segments whose market to read. Each becomes an order of its own: a
  report order or a market order that serves the research order (`serves`), open as long as it. Its id is made from the
  research order and what it asks, so nothing is asked twice, not even across a restart.
- **The next round** comes once all it asked is in, or 3 minutes after it asked, whichever is first. It reads what
  the broker holds for its orders then, so a restart loses nothing but the count of rounds.
- **Asking for nothing new** says it is ready, and the next round comes at once, as the last.
- **Four rounds at most**. A round is the last too when the order would end before another could be waited for: 4
  minutes before its end are kept for concluding.
- **The first round is wide**: six to eight contenders across classes and makers, each asked of what bears on the
  needs, those of safety first. A question on a need of safety or a must that found nothing is asked again another way,
  of the maker's spec sheet or a crash test body, never read as fine.
- **The conclusion is held to the needs**: each want is judged on every need, `yes`, `partly`, `no` or `unknown`, with
  the claim it rests on, and a want that fails a need of safety is dropped. The guide says why these for this person,
  and which contenders lost on which need.
- **A conclusion stands** only with something safe to look for and, once anything was found, a guide that cites at least
  one claim it was given (`Conclusion::founded`). A round that answers otherwise, as a model short of room answers with
  placeholders, has failed. A round may write 32000 tokens, its thinking with them.
- **Concluding** delivers `research.json` and looks no more. Only then does it tell the broker it looked, so the order's
  owner knows the research is done by its finding.
- **A round that fails** is tried again, after 5 s, 15 s, a minute and on, until the order ends.

When the research order ends, its orders are cancelled, by the library's cascade.

## 3. Crates

```
domain/       pure: the brief and its answer, what to look up and the orders it makes, the dossier a round reads, the
              conclusion, and when the next round is
actions/      judge an order, run its research, read what came of its own orders
model/        the model and its instructions
app/          the binary: config, wiring
```

## 4. Running it

Copy `researcher.example.toml` to `researcher.toml` and put a Claude API key in it. Add a counterparty `researcher` to
`infra/clients.toml` and restart the broker.

```
cargo run -p researcher
docker compose -f infra/compose.yaml up -d --build researcher
```
