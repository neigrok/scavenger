# Coordinator

Stands between the bot people write to and the shopper that answers them, so that several shoppers can talk to the same
people through one Telegram bot and be compared side by side. One works behind it now.

```
              ┌──────────────┐ ──► shopper a ─┐
 Telegram ◄──►│ coordinator  │                ├──► broker
              └──────────────┘ ──► shopper b ─┘
```

It holds the bot's token and speaks Telegram's Bot API to the shoppers. Each shopper is an ordinary bot with its own
settings, database and broker client, and knows of no other. Another shopper is one more `[[shopper]]` here and one more
service in compose; none of the code changes.

## Who hears what

- What a person writes goes to **every** shopper.
- A reply goes only to the shopper whose message it answers, and so does a press of a button.
- A message that went to one shopper stays with it: a reply to that goes there too.
- A message whose shopper isn't known, such as one from before the coordinator, counts as nobody's: all hear of it.

## Who says what

- While there is one shopper, what it says goes out as it is. The rest is for several.
- Every message opens with its shopper's letter: `(a) …`. On a card it opens the heading, under the photo.
- A bot has one reaction per message, which can't say whose it is, so a shopper's reaction goes out as a short marked
  reply: `(a) 👍`.
- A call it doesn't know how to mark is refused, so nothing goes out unmarked.

## What it keeps

Its SQLite file has three tables: `updates` that a shopper hasn't confirmed yet, the `cursor` of what was taken from
Telegram, and `messages`, which says whose part of a chat each message is. An update counts as taken only once it is kept for
every shopper it goes to, so a shopper that is down hears it when it is back.

## Running it

`coordinator.toml`, beside its example, holds the bot's token and the shoppers. `COORDINATOR_CONFIG`,
`COORDINATOR_DATABASE` and `COORDINATOR_LISTEN` say where things are. A shopper finds it by `TELEGRAM_API`. Nothing else
may take the bot's updates while it runs: Telegram gives them to one taker.

It listens on compose's own network only, and a shopper is known by the token in its calls' address, as with Telegram.
