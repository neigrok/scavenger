# Runbook

Everything starts from `infra/compose.yaml`, on any machine with Docker. Commands run from the repository
root.

## Start

The first time, write the clients file and each counterparty's settings from their examples, give each client a
token, and fill in each counterparty's keys:

```
cp infra/clients.example.toml infra/clients.toml
cp counterparties/telegram/telegram.example.toml counterparties/telegram/telegram.toml
cp counterparties/carswitch/carswitch.example.toml counterparties/carswitch/carswitch.toml
cp counterparties/automall/automall.example.toml counterparties/automall/automall.toml
cp counterparties/cars24/cars24.example.toml counterparties/cars24/cars24.toml
cp counterparties/dubicars/dubicars.example.toml counterparties/dubicars/dubicars.toml
cp counterparties/yallamotor/yallamotor.example.toml counterparties/yallamotor/yallamotor.toml
cp counterparties/dubizzle/dubizzle.example.toml counterparties/dubizzle/dubizzle.toml
cp counterparties/amazon/amazon.example.toml counterparties/amazon/amazon.toml
cp counterparties/noon/noon.example.toml counterparties/noon/noon.toml
cp counterparties/openweb/openweb.example.toml counterparties/openweb/openweb.toml
cp counterparties/youtube/youtube.example.toml counterparties/youtube/youtube.toml
cp counterparties/reddit/reddit.example.toml counterparties/reddit/reddit.toml
cp coordinator/coordinator.example.toml coordinator/coordinator.toml
cp counterparties/shopper/shopper.example.toml counterparties/shopper/shopper.toml
openssl rand -hex 32
```

Then one command starts everything: Postgres, the broker, the UI, every counterparty, the coordinator and
the shopper behind it.

```
docker compose -f infra/compose.yaml up -d --build
curl http://127.0.0.1:7700/health
```

The broker answers on the host's 127.0.0.1 only: nothing on the network can reach it. Bots and the UI
reach it as `http://broker:7700` on compose's own network.

The UI starts after the broker is healthy and answers on http://127.0.0.1:7701, also on the host only. It
acts as the client `ui`, so the clients file needs that entry (see Clients). If the broker is down,
its pages say so and come back by themselves.

Postgres starts first; the broker waits until it is healthy, then applies any new migrations before it
serves. Postgres is on a network only the broker joins, and nothing publishes its port, so it trusts
every connection without a password.

The counterparties start after the broker is healthy, and each joins the same way:

- **who it is**: its client in `infra/clients.toml` (`telegram`, `carswitch`, `automall`, `cars24`, `dubicars`,
  `yallamotor`, `dubizzle`, `amazon`, `noon`, `openweb`, `youtube`, `reddit`), mounted read-only; it reads its own token
  from there;
- **how it runs**: its own `counterparties/<counterparty>/<counterparty>.toml`, mounted read-only, the only place its keys are;
- **what it keeps**: its own volume (see Data); `openweb`, `youtube`, `reddit` keep nothing.

Their environment says only where things are: `BROKER_URL` and `BROKER_CLIENTS`, as the UI's does. Compose
won't start a counterparty whose settings file is missing. On its first start, the Telegram counterparty asks for the
account's sign-in through its bot ([counterparties/telegram/README.md](../counterparties/telegram/README.md) §3).

The Dubizzle counterparty reads Dubizzle's Algolia index and its listing API directly, so no browser is needed
([counterparties/dubizzle/README.md](../counterparties/dubizzle/README.md) §6).

The Amazon counterparty reads Amazon's search and product answers over plain HTTP, with a cookie jar for its local
challenges ([counterparties/amazon/README.md](../counterparties/amazon/README.md) §5).

The noon counterparty reads noon's own catalog answers over a client that presents Chrome's TLS and headers, with a
jar and a ladder of browser profiles for the challenges Akamai sends. No browser is needed
([counterparties/noon/README.md](../counterparties/noon/README.md) §5).

The DubiCars and YallaMotor counterparties read their stock pages and ads over a client that presents Chrome's TLS and
headers, which passes Cloudflare's challenge; no browser is needed
([counterparties/dubicars/README.md](../counterparties/dubicars/README.md),
[counterparties/yallamotor/README.md](../counterparties/yallamotor/README.md)).

The open web counterparty brings reports, not things. It searches with Claude's own web search, so it needs no more than a
Claude key ([counterparties/openweb/README.md](../counterparties/openweb/README.md) §4).

The YouTube counterparty brings reports too, from what is said in videos. Its image has yt-dlp, which searches YouTube
and tells where a video's captions are; each build takes yt-dlp's latest release, so when YouTube changes and its
searches start failing, a rebuild is the first thing to try
([counterparties/youtube/README.md](../counterparties/youtube/README.md) §4).

The Reddit counterparty brings reports from threads, read in two public archives of Reddit, Arctic Shift and then
PullPush, which need no account. Both are kept by volunteers: when both fail, its log says what each answered, and the
look is tried again ([counterparties/reddit/README.md](../counterparties/reddit/README.md) §3, §4).

Maintenance keeps the operator's chat with the maintenance bot, and every service reaches the operator through it,
showing it the token it shows the broker: a service tells, shows a code to scan or asks, and the operator's answers
and commands wait in maintenance until the service reads them. It also watches every container through `docker`, a
read-only proxy of the Docker socket, and tells the operator of what goes wrong: a warning or error a service logs,
folded to a line an hour, a crash, a failing health check, and each one's end. It runs from
`maintenance/maintenance.toml`, mounted read-only, and keeps its SQLite file in its own volume
([maintenance/README.md](../maintenance/README.md)).

The shopper talks to its people through a bot of its own, apart from the maintenance bot, which hears of its
troubles through maintenance. It runs from `counterparties/shopper/shopper.toml`, mounted read-only, reaches the broker as
the client `shopper` of `infra/clients.toml`, and keeps its SQLite file in its own volume
([counterparties/shopper/README.md](../counterparties/shopper/README.md) §8).

## Compare two shoppers

Two shoppers with different settings, such as their models, can answer the same people side by side. Give the second its
own `counterparties/shopper/shopper-b.toml`, with its own `bot_token` and `client = "shopper-b"`, a client of that id in
`infra/clients.toml`, and a `[[shopper]]` of its own in `coordinator/coordinator.toml`. Then restart the broker and the coordinator, and run:

```
docker compose -f infra/compose.yaml --profile compare up -d
```

## Upgrade

Pull the new code and run the start command again: compose rebuilds the images and replaces the containers.
The broker stops gracefully on SIGTERM; the Telegram counterparty ends the step it is on first, for up to two
minutes. The images build in one shared cargo cache and take turns in it.

## Clients

Every bot, and anyone calling the broker by hand, is a counterparty in `infra/clients.toml`: an id (1 to 64 of
`a-z`, `0-9` and `-`; `me` is taken by `/counterparties/me`) and a token of at least 32 characters. Any of them
places orders, and takes them once it registers. Git ignores the file. Every request except `/health` needs
`Authorization: Bearer <token>`.

To add a client, add a `[[client]]` entry with a new `openssl rand -hex 32` token, then restart the broker:

```
docker compose -f infra/compose.yaml restart broker
```

The broker refuses to start on an id listed twice, a token shared by two clients or one that is too short,
and says which client is wrong. It never logs a token.

Every other app reads its own entry from the same file at start: the UI `ui`, the shopper `shopper`, and
`telegram`, `carswitch`, `automall`, `cars24`, `dubizzle`, `amazon`, `noon`, `openweb`, `youtube`, `reddit`. Each refuses to start if its entry is missing,
and says which. After changing an entry, restart the broker and that app:

```
docker compose -f infra/compose.yaml restart broker ui
```

## Scout

`scout` places orders from a command line, for an agent on this computer ([scout/README.md](../scout/README.md)). Add
the client `scout` and restart the broker (see Clients), then build it and connect this computer, once:

```
cargo build --release -p scout
target/release/scout connect --clients infra/clients.toml
```

From then on, copy `target/release/scout` into any folder where an agent works; `./scout --help` tells it the rest.

## Data

The database lives in the volume `scavenger_postgres`, and the findings' files in `scavenger_data`,
mounted at the broker's `/data`. Each counterparty keeps its own volume at its `/data`: `scavenger_telegram` holds
the mirror and the account's session, which is the account itself and as secret as `telegram.toml`;
`scavenger_carswitch`, `scavenger_automall`, `scavenger_cars24`, `scavenger_dubizzle`, `scavenger_amazon` and `scavenger_noon` hold the answers.
`scavenger_shopper` holds what the shopper keeps: its people's messages. `down` and `up` keep them all; only
`docker compose -f infra/compose.yaml down --volumes` deletes them. There are no backups.

To move a mirror made by `cargo run -p telegram` into its volume, once, stop that counterparty first (Telegram
revokes a session two counterparties use at once), then:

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
docker compose -f infra/compose.yaml logs -f telegram carswitch automall cars24 dubizzle amazon noon openweb youtube reddit
```

One JSON line per event. Every request logs its method, route, status and duration, never a token or a
body. `RUST_LOG` (default `info`) sets the level.

## Contract run

`contract/` plays the contract of [docs/order-broker.md](../docs/order-broker.md) over plain HTTP, as the clients
`contract-1` to `contract-5`: the first two place orders, the other three take them. It plays against a broker of its
own, which `infra/compose.contract.yaml` runs as the compose project `scavenger-contract` on 127.0.0.1:7710 with the
image `scavenger/broker`: it starts it, and removes it with all it kept once the run ends, whatever it came to. The
live broker never sees its counterparties, and the bots go on as they are. Add the five clients to
`infra/clients.toml` first, as in the example. Then, from the repository root:

```
cargo run -p contract -- play
```

It sends every write twice, as a client whose answer was lost would, and wants the same answer back. In
order, it:

- registers two counterparties and unregisters the third, so it can register late;
- publishes an order that one counterparty answers yes and the other no, and neither answer changes;
- reserves after the yes and not after the no, uploads a page and photos, readies them, downloads one, and
  releases a slot;
- registers the third counterparty, which is offered the order, says yes and reserves a slot;
- restarts its broker while that counterparty streams a file, and finds the earlier file of that name untouched;
- places an order serving that one, by the counterparty that said yes, which the one that said no can't, nor one
  that outlives it;
- cancels the order, which only its owner can do; then nothing serves it, and the counterparty cancels what it
  placed for it;
- lets an order expire with an open slot, whose file is then gone;
- runs a schedule every minute for three runs, each cancelling the order before, then ends it;
- reads the event log from seq 1: no seq is missing, and the run's own events are exactly those it
  caused, in that order.

It prints one line per step with the seconds since it started, and stops at the first broken promise,
saying what it wanted and what it got. Every run starts from an empty broker, so it can run at any time.

## After a crash, a reboot or a sleep

- The containers restart by themselves unless they were stopped on purpose (`restart: unless-stopped`).
- After a reboot it comes back when Docker does. On a Mac, Docker Desktop must start at sign-in: Settings →
  General → "Start Docker Desktop when you sign in to your computer".
- While the host sleeps, nothing runs. On wake, the broker's clock tick catches up: every order whose
  `active_until` passed during the sleep ends at once, with `ended_at` = its `active_until`.
