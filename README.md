# scavenger

Finds things for you. Counterparties place orders for what they want and take each other's orders to look for
it, and the broker between them keeps every order, answer and finding. This repository holds all of it.

## What lives where

```
docs/                 the contracts every part builds against
  order-broker.md       the broker: orders, offers, slots, findings, events, API
  order-content.md      what owners put in an order, for counterparties to read
  market-orders.md      an order for a market: what such things are offered for, a line each
  report-orders.md      an order for a report: what is said of a thing, by whom and where
  offers.md             a thing on offer in typed values, as its finding tells it
  rolls.md              all a place lists for an order that is asked again and again
  ui.md                 the UI: a console that places orders, its pages, how it stays live
broker/               the order broker, in Rust
  domain/               the rules, pure: orders, offers, slots, schedules
  actions/              one file per action: load through repositories, decide in domain, write
  store/                Postgres: migrations and repositories
  api/                  HTTP: one file per route, identity, errors
  app/                  the binary: config, wiring, the clock tick, the scheduler
contract/             plays the broker's contract against a broker of its own, over HTTP, once
counterparties/       one folder per counterparty, named after the source it searches or the part it plays
  amazon/               what amazon.ae sells, new or cheaper, for as long as an order is active
  automall/             used cars on automall.ae, all its stock read each hour
  cars24/               used cars on cars24.ae, all its stock read every other hour
  carswitch/            used cars on carswitch.com
  dubicars/             used cars on dubicars.com, its pages read each hour
  dubizzle/             cars, property and the rest on dubizzle.com, searched only while an order is fresh
  noon/                 what noon.com sells in the UAE, new or renewed, for as long as an order is active
  openweb/              reports from the open web: what owners, tests and authorities say about a thing
  reddit/               reports from Reddit: what owners and others say in threads, each claim at its comment
  shopper/              a personal shopper over Telegram: finds what is on offer, ranks all of it by what decides the
                        purchase, and advises the one to take
  telegram/             flea-market chats on Telegram, mirrored and read
  yallamotor/           used cars on yallamotor.com, all its stock read each hour
  youtube/              reports from YouTube: what reviewers and owners say in videos, at the moment they say it
coordinator/          lets several shoppers talk to the same people through one Telegram bot, to compare them
maintenance/          keeps the operator's chat with the maintenance bot, for every service to tell and ask through
  domain/               pure: questions and their answers, commands, the operator's words read against them, the
                        watch that folds the services' troubles
  actions/              one file per action: tell, ask, hear what the operator writes or presses, read what was said
  store/                SQLite: questions, what was said to each service, commands
  chat/                 the maintenance bot: the operator's chat drawn and heard
  docker/               the Docker engine, read only: what happens to the containers and what they log
  api/                  HTTP: one file per route, identity by the broker's tokens, errors
  app/                  the binary: config, wiring, the loop that hears the operator
libs/                 what every bot shares
  clients/              infra/clients.toml, read the same way by the broker and by every client of it
  counterparty/         the broker from a counterparty's side: placing orders (its log, orders, schedules and their
                        runs, findings and their files, who takes orders), and taking them (every order answered
                        and looked for on its own)
  counterparty-domain/  pure: the answer a counterparty gives an order, and the market, the report and the roll it writes
  order-content/        an order content's terms and segment as a model writes them, read the same way by all
  telegram-bot/         Telegram's Bot API in plain words: updates, messages with buttons, photos, albums,
                        presses
  operator/             maintenance from a service's side: tell the operator, show a code, ask, hear commands
  llm/                  Claude, behind a port: one structured answer, asked each prompt once while its answer
                        reads, one answer from the open web, or a conversation whose turns call tools
  used-cars-domain/     pure: an ad, what a market lists cars by, an order read as a query, the index of what is for sale
  used-cars-actions/    an order judged and looked for in the index, an ad delivered; the port a cars site answers
  used-cars/            orders read by the model, answers kept, and the runner of a site that is read whole each time
  web/                  a site read like a person reads it: a plain client, a client that presents a browser's
                        TLS and headers, a real Chromium for its challenges, one session and a polite pace
scout/                the broker from a command line, for an agent on this computer: one executable to copy into its
                      folder, which remembers there what it found and what was seen
ui/                   the web UI: a console that places orders, rendered on its own small server
infra/                starts everything, anywhere Docker runs
  compose.yaml          everything: the broker, its Postgres, the UI and every counterparty
  compose.test.yaml     a throwaway Postgres for the tests
  clients.example.toml  the shape of clients.toml: every counterparty and its token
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
(`openssl rand -hex 32`), and copy each counterparty's `<name>.example.toml` next to it as `<name>.toml` and fill
it in. Then one command starts the broker, the UI and every counterparty:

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

Cargo never drops an old build, so `target/debug` grows with every edit. `scripts/clean-caches.sh` cleans it once it
passes 15 GB (or the GB it is given) and keeps the dependencies built, so the next build takes a minute or two.

`cargo run -p contract -- play` starts a broker of its own and plays five counterparties against it, two placing
orders and three taking them, through the whole contract in about three minutes, restarting the broker once, then
checks the event log and removes the broker ([infra/RUNBOOK.md](infra/RUNBOOK.md#contract-run)).
