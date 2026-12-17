# scavenger

Finds things for you. Seekers say what they want, finders look for it, and the broker between them keeps
every order, answer and finding. This repository holds all of it.

## What lives where

```
docs/                 the contracts every part builds against
  order-broker.md       the broker: orders, offers, slots, findings, events, API
  order-content.md      what seekers put in an order, for finders to read
  market-orders.md      an order for a market: what such things are offered for, a line each
  report-orders.md      an order for a report: what is said of a thing, by whom and where
  ui.md                 the UI: a seeker console, its pages, how it stays live
broker/               the order broker, in Rust
  domain/               the rules, pure: orders, offers, slots, schedules
  actions/              one file per action: load through repositories, decide in domain, write
  store/                Postgres: migrations and repositories
  api/                  HTTP: one file per route, identity, errors
  app/                  the binary: config, wiring, the clock tick, the scheduler
contract/             plays the broker's contract against a running broker, over HTTP, once
finders/              one folder per finder, named after the source it searches
  amazon/               what amazon.ae sells, new or cheaper, for as long as an order is active
  carswitch/            used cars on carswitch.com
  dubizzle/             cars, property and the rest on dubizzle.com, searched only while an order is fresh
  noon/                 what noon.com sells in the UAE, new or renewed, for as long as an order is active
  openweb/              reports from the open web: what owners, tests and authorities say about a thing
  telegram/             flea-market chats on Telegram, mirrored and read
libs/                 what every bot shares
  clients/              infra/clients.toml, read the same way by the broker and by every client of it
  finder/               the broker's finder side: its client, and every order answered and looked for on its own
  finder-domain/        pure: the answer every finder gives an order
  seeker/               the broker's seeker side: its client, its log, orders, schedules and their runs,
                        findings and their files, the finders
  telegram-bot/         Telegram's Bot API in plain words: updates, messages with buttons, photos, albums,
                        presses
  operator/             a Telegram bot to the person running a bot: alerts, questions, sign-ins
  llm/                  Claude, behind a port: one structured answer, asked each prompt once while its answer
                        reads, one answer from the open web, or a conversation whose turns call tools
  web/                  a site read like a person reads it: a plain client, a client that presents a browser's
                        TLS and headers, a real Chromium for its challenges, one session and a polite pace
seekers/              one folder per seeker, named after the part it plays for people
  shopper/              a personal shopper over Telegram: has finders look, and sends back the few things worth
                        choosing between
ui/                   the web UI: a seeker console, rendered on its own small server
infra/                starts everything, anywhere Docker runs
  compose.yaml          everything: the broker, its Postgres, the UI and every finder
  compose.test.yaml     a throwaway Postgres for the tests
  clients.example.toml  the shape of clients.toml: every client, its role and token
  RUNBOOK.md
Cargo.toml            the Rust workspace: the broker and every Rust bot
```

## How the parts fit

- Parts talk only over HTTP and JSON, as [docs/order-broker.md](docs/order-broker.md) says. No part imports
  another's code: a bot never depends on a broker crate, and the broker knows nothing about any bot.
- Inside the broker, dependencies point one way: `domain` ← `actions` ← `store`, `api` ← `app`. `domain`
  depends on nothing that does IO.
- Each bot picks its language. A Rust bot joins the root Cargo workspace; a Python bot is its own uv
  project.
- Every part that runs has a Dockerfile in its own folder. `infra/compose.yaml` builds and starts them all.
- Every app joins the same way: its client in `infra/clients.toml`, whose token it reads from there; its own
  git-ignored `<app>.toml` for its settings and secrets; its own volume for what it keeps. The environment
  only says where things are: `BROKER_URL`, `BROKER_CLIENTS` and the app's own paths.

## Run it

The first time, copy `infra/clients.example.toml` to `infra/clients.toml` and give each client a token
(`openssl rand -hex 32`), and copy each finder's `<finder>.example.toml` next to it as `<finder>.toml` and fill
it in. Then one command starts the broker, the UI and every finder:

```
docker compose -f infra/compose.yaml up -d --build
curl http://127.0.0.1:7700/health
```

[infra/RUNBOOK.md](infra/RUNBOOK.md) covers clients, upgrades, logs, restarts and the contract run. The
broker serves the whole API of [docs/order-broker.md](docs/order-broker.md) §8; every route but `/health`
needs a client's token. The plan is the Windmill tree
[Scavenger · the order broker](https://windmill.works/#/app/t_a229c6035940b807).

## Check it

The tests need a Postgres at the `DATABASE_URL` in [.env](.env); `infra/compose.test.yaml` starts a
throwaway one.

```
docker compose -f infra/compose.test.yaml up -d
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
scripts/check-architecture.sh
```

CI runs the same four on every push. The last one fails when a dependency points the wrong way: a bot on a
broker crate, `domain` on anything that does IO, or a broker crate out of its order.

Against the broker compose started, `cargo run -p contract -- play` plays two seekers and three finders
through the whole contract in about three minutes, restarting the broker once, then checks the event log
([infra/RUNBOOK.md](infra/RUNBOOK.md#contract-run)).
