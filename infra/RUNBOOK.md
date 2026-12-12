# Runbook

Everything starts from `infra/compose.yaml`, on any machine with Docker. Commands run from the repository
root.

## Start

The first time, write the clients file from its example and give each client a token:

```
cp infra/clients.example.toml infra/clients.toml
openssl rand -hex 32
```

Then:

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

## Upgrade

Pull the new code and run the start command again: compose rebuilds the image and replaces the container.
The broker stops gracefully on SIGTERM.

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

The UI reads its own entry, `ui-seeker`, from the same file at start, and refuses to start if the entry is
missing or isn't a seeker. After changing that entry, restart both:

```
docker compose -f infra/compose.yaml restart broker ui
```

## Data

The database lives in the volume `scavenger_postgres`, and the findings' files in `scavenger_data`,
mounted at the broker's `/data`. `down` and `up` keep both; only
`docker compose -f infra/compose.yaml down --volumes` deletes them. There are no backups.

To look inside:

```
docker compose -f infra/compose.yaml exec postgres psql --username broker
```

## Logs

```
docker compose -f infra/compose.yaml logs -f broker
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

## Soak

`contract soak` runs as the compose service `soak`, started only when asked, as the clients `soak-seeker`
and `soak-finder` (add them as in the example). It puts the schedule
`50a60000-0000-4000-8000-000000000001`, every 10 minutes with `active_for` `PT15M`, and fills each of its
orders: answers yes, reserves one slot, uploads a photo and marks it ready. Every step can be repeated, so
after any failure it registers again and carries on from the `events_seq` of that answer.

```
docker compose -f infra/compose.yaml --profile soak up -d --build soak
docker compose -f infra/compose.yaml --profile soak logs -t soak
docker compose -f infra/compose.yaml --profile soak stop soak
```

Stopping the service leaves the schedule running; to end it, `DELETE /schedules/50a60000-…` as
`soak-seeker`. An ended schedule never runs again, so the player refuses it, as it does a paused one: a
new soak takes a new id, `--schedule` or `SOAK_SCHEDULE`, given to the player and the verdict alike.

To judge it, on the Mac it ran on (the sleeps come from `pmset -g log`):

```
cargo run -p contract -- soak-verdict
```

It judges in awake time, the time the Mac was not asleep, so a sleep of any length excuses what it
held up and nothing more. It checks:

- every order but the latest ended, cancelled by the next run or expired at its `active_until`;
- every expiry was logged within a minute of awake time;
- every run is named by the latest fire time before it, so none caught up on missed ones;
- no fire time went a minute of awake time without a run;
- every order but the latest has one slot, ready, unless it was active for under a minute of awake time;
- the log has no gap in `seq`.

It lists every broken promise, not only the first. Orders published before this Mac's power log begins (it
keeps about a week) go unjudged, and the verdict says how many. A reboot, or Docker stopped while the Mac
was awake, counts as awake time: what they held up shows as broken, with the times to match them against.

## After a crash, a reboot or a sleep

- The containers restart by themselves unless they were stopped on purpose (`restart: unless-stopped`).
- After a reboot it comes back when Docker does. On a Mac, Docker Desktop must start at sign-in: Settings →
  General → "Start Docker Desktop when you sign in to your computer".
- While the host sleeps, nothing runs. On wake, the broker's clock tick catches up: every order whose
  `active_until` passed during the sleep ends at once, with `ended_at` = its `active_until`.
