# Maintenance

Maintenance keeps the operator's chat with the maintenance bot. It is the only process that reads the bot, since
Telegram lets one reader at a time, and every service reaches the operator through it over HTTP.

## 1. What a service does through it

A service shows maintenance the token it shows the broker, from `infra/clients.toml`, and:

- **tells** the operator a line: `POST /notes {text}`. The line comes headed with the service's name.
- **shows** a code to scan, drawn from a link: `POST /codes {link, caption}`.
- **asks** a question by a key of its own: `PUT /questions/{key} {text, choices?, secret?}`. A question asked again
  by the same key is the same question until the service has taken its answer: it is shown once and answered once.
  Asked again after that, the service has lost the answer, so it is shown anew. An open question asked in other words
  is shown again in those; asked in another form, it is refused (409), since its buttons would answer something else.
  A question with choices is a message with a button each; one without waits for a reply in words. A secret answer
  is wiped from the chat once it is read.
- **names its commands**: `PUT /commands {commands: [{name, about}]}`, in place of those it named before. A name
  another service holds is refused (409); `/help` and `/start` are the bot's own.
- **reads what the operator said** to it: `GET /said?offset&limit&wait`, oldest first, each an answer
  `{id, answer: {key, answer}}` or a command `{id, command: {name, words}}`. With `wait` (up to 30 s) it waits for
  something to be said. What it has taken it forgets: `DELETE /said/{id}`, forgotten twice as good as once.

`GET /health` asks nothing of the caller. `libs/operator` is the client every service uses.

## 2. What the operator does

In their chat with the bot, the operator:

- presses a question's button, which answers it; the question is settled in place with the choice;
- replies to a question in words, or writes without replying when one question alone waits for words;
- writes `/name words` to give a service's command, and `/help` for the commands named.

What they write is answered when it fits nothing: no question waits, several do and the reply names none, or no
service named the command.

## 3. The watch

Maintenance watches every container of the compose project through `docker`, a socket proxy that lets only reading
through: what happens to each container, and what it logs from now on. It tells the operator:

- a warning or an error a service logged, as its message and error: the first of a kind at once, and its repeats
  in one line once its hour is out, with the last of them; a kind quiet for an hour is told at once again;
- a service that stopped on its own, with its exit code, and that it runs again once it has run for two minutes;
  a stop someone asked for, as a deploy's, is no trouble;
- a service whose health check fails, and that it is healthy again.

Every service logs a warning only when someone gets less for it and nothing will mend it on its own: a trouble a
service meets as it should, as a site's challenge it backs off from, is information. Starts and stops are the watch's
to tell, so a service tells the operator only what the watch can't see, as a chat it waits to be let into.

The proxy cuts a log quiet for 10 minutes, so a container's log is read on from its last line until the container
stops: a service's first trouble after a long quiet is told like any other.

Its own service and the proxy go unwatched: telling their troubles would only add to them. Without
`MAINTENANCE_DOCKER`, as in `cargo run`, nothing is watched.

## 4. Running it

`maintenance/maintenance.toml`, next to its example, git-ignored, holds the bot's token and the operator's chat. To
find the chat, write to the bot, then:

```
cargo run -p maintenance -- bot-chats
```

It listens on `MAINTENANCE_LISTEN` (`127.0.0.1:7702`), keeps its SQLite file at `MAINTENANCE_DATABASE`
(`maintenance/data/maintenance.db`) and reads the services' tokens from `BROKER_CLIENTS` (`infra/clients.toml`).
When it stops on an error, it tells the operator so itself.

## 5. Layout

```
domain/   pure: questions, their forms and answers, commands, the operator's words read against them, the watch
actions/  one file per action: tell, show a code, ask, name commands, read and forget what was said, hear words
          and presses
store/    SQLite: questions, what was said to each service, commands, each in its table; a batch in one transaction
chat/     the maintenance bot: questions drawn as messages with buttons or waiting for a reply, codes as photos
docker/   the Docker engine, read through its proxy: the project's containers, their events and their logs
api/      HTTP: one file per route, identity by the broker's tokens, errors
app/      the binary: config, wiring, the loop that hears the operator, the loop that keeps the watch
```
