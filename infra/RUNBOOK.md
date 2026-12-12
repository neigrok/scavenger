# Runbook

Everything starts from `infra/compose.yaml`, on any machine with Docker. Commands run from the repository
root.

## Start

```
docker compose -f infra/compose.yaml up -d --build
curl http://127.0.0.1:7700/health
```

The broker answers on the host's 127.0.0.1 only: nothing on the network can reach it. Bots and the UI,
once they exist, reach it as `http://broker:7700` on compose's own network.

Postgres starts first; the broker waits until it is healthy, then applies any new migrations before it
serves. Postgres is on a network only the broker joins, and nothing publishes its port, so it trusts
every connection without a password.

## Upgrade

Pull the new code and run the start command again: compose rebuilds the image and replaces the container.
The broker stops gracefully on SIGTERM.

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

## After a crash, a reboot or a sleep

- The containers restart by themselves unless they were stopped on purpose (`restart: unless-stopped`).
- After a reboot it comes back when Docker does. On a Mac, Docker Desktop must start at sign-in: Settings →
  General → "Start Docker Desktop when you sign in to your computer".
- While the host sleeps, nothing runs. On wake, the broker's clock tick catches up: every order whose
  `active_until` passed during the sleep ends at once, with `ended_at` = its `active_until`.
