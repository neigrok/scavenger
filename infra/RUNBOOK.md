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

## Upgrade

Pull the new code and run the start command again: compose rebuilds the image and replaces the container.
The broker stops gracefully on SIGTERM.

## Data

Everything the broker keeps lives in the volume `scavenger_data`, mounted at `/data`. `down` and `up` keep
it; only `docker compose -f infra/compose.yaml down --volumes` deletes it. There are no backups.

## Logs

```
docker compose -f infra/compose.yaml logs -f broker
```

One JSON line per event. Every request logs its method, route, status and duration, never a token or a
body. `RUST_LOG` (default `info`) sets the level.

## After a crash, a reboot or a sleep

- The container restarts by itself unless it was stopped on purpose (`restart: unless-stopped`).
- After a reboot it comes back when Docker does. On a Mac, Docker Desktop must start at sign-in: Settings →
  General → "Start Docker Desktop when you sign in to your computer".
- While the host sleeps, nothing runs. On wake, the broker's clock tick catches up: every order whose
  `active_until` passed during the sleep ends at once, with `ended_at` = its `active_until`.
