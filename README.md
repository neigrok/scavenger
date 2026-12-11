# scavenger

Finds things for you. Seekers say what they want, finders look for it, and the broker between them keeps
every order, answer and finding. This repository holds all of it.

## What lives where

```
docs/                 the contracts every part builds against
  order-broker.md       the broker: orders, offers, slots, findings, events, API
  order-content.md      what seekers put in an order, for finders to read
broker/               the order broker, in Rust
  domain/               the rules, pure: orders, offers, slots, schedules
  actions/              one file per action: load through repositories, decide in domain, write
  store/                SQLite: migrations and repositories
  api/                  HTTP: one file per route, identity, errors
  app/                  the binary: config, wiring, the clock tick, the scheduler
finders/              one folder per finder, named after the source it searches
seekers/              one folder per seeker, named after what it looks for
ui/                   the web UI
infra/                starts everything, anywhere Docker runs
  compose.yaml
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

## Run it

```
docker compose -f infra/compose.yaml up -d
```

Not built yet: the plan is the Windmill tree
[Scavenger · the order broker](https://windmill.works/#/app/t_a229c6035940b807).
