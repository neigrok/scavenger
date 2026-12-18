# Runbook

Everything starts from `infra/compose.yaml`, on any machine with Docker. Commands run from the repository
root.

## Start

The first time, write the clients file and each finder's settings from their examples, give each client a
token, and fill in each finder's keys:

```
cp infra/clients.example.toml infra/clients.toml
cp finders/telegram/telegram.example.toml finders/telegram/telegram.toml
cp finders/carswitch/carswitch.example.toml finders/carswitch/carswitch.toml
cp finders/dubizzle/dubizzle.example.toml finders/dubizzle/dubizzle.toml
cp finders/amazon/amazon.example.toml finders/amazon/amazon.toml
cp finders/noon/noon.example.toml finders/noon/noon.toml
cp finders/openweb/openweb.example.toml finders/openweb/openweb.toml
cp seekers/shopper/shopper.example.toml seekers/shopper/shopper.toml
openssl rand -hex 32
```

Then one command starts everything: Postgres, the broker, the UI, every finder and the shopper.

```
docker compose -f infra/compose.yaml up -d --build
curl http://127.0.0.1:7700/health
```

The broker answers on the host's 127.0.0.1 only: nothing on the network can reach it. Bots and the UI
reach it as `http://broker:7700` on compose's own network.

The UI starts after the broker is healthy and answers on http://127.0.0.1:7701, also on the host only. It
acts as the client `ui-seeker`, so the clients file needs that entry (see Clients). If the broker is down,
its pages say so and come back by themselves.

Postgres starts first; the broker waits until it is healthy, then applies any new migrations before it
serves. Postgres is on a network only the broker joins, and nothing publishes its port, so it trusts
every connection without a password.

The finders start after the broker is healthy, and each joins the same way:

- **who it is**: its client in `infra/clients.toml` (`telegram`, `carswitch`, `dubizzle`, `amazon`, `noon`,
  `openweb`), mounted read-only; it reads its own token from there;
- **how it runs**: its own `finders/<finder>/<finder>.toml`, mounted read-only, the only place its keys are;
- **what it keeps**: its own volume (see Data); `openweb` keeps nothing.

Their environment says only where things are: `BROKER_URL` and `BROKER_CLIENTS`, as the UI's does. Compose
won't start a finder whose settings file is missing. On its first start, the Telegram finder asks for the
account's sign-in through its bot ([finders/telegram/README.md](../finders/telegram/README.md) §3).

The Dubizzle finder reads Dubizzle's Algolia index and its listing API directly, so no browser is needed
([finders/dubizzle/README.md](../finders/dubizzle/README.md) §6).

The Amazon finder reads Amazon's search and product answers over plain HTTP, with a cookie jar for its local
challenges ([finders/amazon/README.md](../finders/amazon/README.md) §5).

The noon finder reads noon's own catalog answers over a client that presents Chrome's TLS and headers, with a
jar and a ladder of browser profiles for the challenges Akamai sends. No browser is needed
([finders/noon/README.md](../finders/noon/README.md) §5).

The open web finder brings reports, not things. It searches with Claude's own web search, so it needs no more than a
Claude key ([finders/openweb/README.md](../finders/openweb/README.md) §4).

The shopper talks to its people through a bot of its own, apart from the finders' maintenance bot, which
hears of its troubles. It runs from `seekers/shopper/shopper.toml`, mounted read-only, reaches the broker as
the seeker `shopper` of `infra/clients.toml`, and keeps its SQLite file in its own volume
([seekers/shopper/README.md](../seekers/shopper/README.md) §8).

## Upgrade

Pull the new code and run the start command again: compose rebuilds the images and replaces the containers.
The broker stops gracefully on SIGTERM; the Telegram finder ends the step it is on first, for up to two
minutes. The images build in one shared cargo cache and take turns in it.

## Clients

Every bot, and anyone calling the broker by hand, is a client in `infra/clients.toml`: an id (1 to 64 of
`a-z`, `0-9` and `-`; `me` is taken by `/finders/me`), a role (`seeker` or `finder`) and a token of at
least 32 characters. Git ignores the file. Every request except `/health` needs
`Authorization: Bearer <token>`.

To add a client, add a `[[client]]` entry with a new `openssl rand -hex 32` token, then restart the broker:

```
docker compose -f infra/compose.yaml restart broker
```

The broker refuses to start on an id listed twice, a token shared by two clients or one that is too short,
and says which client is wrong. It never logs a token.

Every other app reads its own entry from the same file at start: the UI `ui-seeker`, a seeker; the finders
`telegram`, `carswitch`, `dubizzle`, `amazon`, `noon` and `openweb`. Each refuses to start if its entry is missing or
has the other role, and says which. After changing an entry, restart the broker and that app:

```
docker compose -f infra/compose.yaml restart broker ui
```

## Data

The database lives in the volume `scavenger_postgres`, and the findings' files in `scavenger_data`,
mounted at the broker's `/data`. Each finder keeps its own volume at its `/data`: `scavenger_telegram` holds
the mirror and the account's session, which is the account itself and as secret as `telegram.toml`;
`scavenger_carswitch`, `scavenger_dubizzle`, `scavenger_amazon` and `scavenger_noon` hold the answers.
`scavenger_shopper` holds what the shopper keeps: its people's messages. `down` and `up` keep them all; only
`docker compose -f infra/compose.yaml down --volumes` deletes them. There are no backups.

To move a mirror made by `cargo run -p telegram` into its volume, once, stop that finder first (Telegram
revokes a session two finders use at once), then:

```
docker compose -f infra/compose.yaml run --rm --no-deps --user root --entrypoint sh \
  --volume "$PWD/data:/from:ro" telegram \
  -c 'cp /from/telegram.db* /from/telegram.session* /data/ && chown telegram /data/* && chmod 600 /data/telegram.session*'
```

To look inside:

```
docker compose -f infra/compose.yaml exec postgres psql --username broker
```

## Logs

```
docker compose -f infra/compose.yaml logs -f broker
docker compose -f infra/compose.yaml logs -f telegram carswitch dubizzle amazon noon openweb
```

One JSON line per event. Every request logs its method, route, status and duration, never a token or a
body. `RUST_LOG` (default `info`) sets the level.

## Contract run

`contract/` plays the contract of [docs/order-broker.md](../docs/order-broker.md) against the broker
compose started, over plain HTTP, as the clients `contract-seeker-1`, `contract-seeker-2` and
`contract-finder-1` to `-3`. Add them to `infra/clients.toml` first, as in the example, and restart the
broker. Then, from the repository root:

```
cargo run -p contract -- play
```

It sends every write twice, as a client whose answer was lost would, and wants the same answer back. In
order, it:

- registers two finders and unregisters the third, so it can register late;
- publishes an order that one finder answers yes and the other no, and neither answer changes;
- reserves after the yes and not after the no, uploads a page and photos, readies them, downloads one, and
  releases a slot;
- registers the third finder, which is offered the order, says yes and reserves a slot;
- restarts the broker (`docker compose -f infra/compose.yaml restart broker`) while that finder streams a
  file, and finds the earlier file of that name untouched;
- cancels the order, which only its seeker can do;
- lets an order expire with an open slot, whose file is then gone;
- runs a schedule every minute for three runs, each cancelling the order before, then ends it;
- reads the event log from seq 1: no seq is missing, and the run's own events are exactly those it
  caused, in that order.

It prints one line per step with the seconds since it started, and stops at the first broken promise,
saying what it wanted and what it got. Its orders all end and its schedule ends, so it can run again at
any time; every run uses new ids.

## After a crash, a reboot or a sleep

- The containers restart by themselves unless they were stopped on purpose (`restart: unless-stopped`).
- After a reboot it comes back when Docker does. On a Mac, Docker Desktop must start at sign-in: Settings →
  General → "Start Docker Desktop when you sign in to your computer".
- While the host sleeps, nothing runs. On wake, the broker's clock tick catches up: every order whose
  `active_until` passed during the sleep ends at once, with `ended_at` = its `active_until`.
