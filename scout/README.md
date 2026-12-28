# scout

The broker from a command line, for an agent that works on this computer. It is one executable: copy it into the
agent's folder, and `./scout --help` tells the agent all it needs.

```
 agent ──► scout ──publish, read──► broker ──► every source that takes orders
             │
             └──► .scout/ beside the executable: orders, items, what was seen
```

It reaches the broker only through its API ([order-broker.md](../docs/order-broker.md)), as the client `scout`, over
[`libs/counterparty`](../libs/counterparty/README.md)'s `placing`. It takes no orders.

## 1. Set it up

Once for the computer: add the client `scout` to `infra/clients.toml`, restart the broker, then

```
cargo build --release -p scout
target/release/scout connect --clients infra/clients.toml
```

`connect` asks the broker whether it takes the token, and keeps the address and the token in
`~/.config/scout/connection.toml`, which only you can read. After that a copy of `target/release/scout` works in any
folder. Each folder has its own `.scout/`, so agents in different folders don't mix up what they have seen.

## 2. What it promises

- **Numbers are for good.** An order is `o1`, an item `i17`, and neither number is ever given to another. An item is one
  ad of one source, known by the `ref` its source gives it. Two ads of the same thing are two items.
- **Nothing is seen until it is confirmed.** `scout new` tells the same items until `scout seen <cursor>`. A cursor
  confirms what was told by then, so what is heard in between stays new.
- **A seen item comes back only when it changed**: its price, or another value its source lists. A new title alone isn't
  told. The answer says what changed, against what it said when it was seen.
- **No order is placed twice.** It is kept with its id before it is sent. If the broker's answer is lost, it is sent once
  more under the same id, and after that `scout new` finds out whether the broker has it.
- **Every answer says how fresh it is**: which sources looked and when, who couldn't and why, who never finished, and
  whether the broker could be asked at all.
- **What isn't known is null**, and a price of 0 counts as none.
- **What doesn't fit is marked, not hidden.** Dubizzle, say, can't search by year or mileage, and brings all it has. An
  item whose own listed number breaks a hard `--min`, `--max` or the budget comes last, with the reason.
- **The seller's words stand apart**, each line marked: the description or the seller's notes in the source's record, or the message
  itself.
  CarSwitch, Automall and Cars24 give none, so theirs are null.

## 3. How it is built

One crate, whose modules depend one way:

```
domain/       pure: orders and how far their sources are, items and what is new of them, the catalogue that takes
              findings in, the batch of what changes, and an order's
              conditions held against an ad
store/        SQLite: orders, items with all they ever said, and a batch written whole or not at all
actions/      one file per action: place, sync, read, confirm, show, cancel
answers/      what an action came to, in words and as JSON; what is too long to print goes to .scout/results/
cli.rs        the commands, and the help
connection.rs the broker's address and token, kept for the whole computer
home.rs       the folder it remembers things in
```

Every command that reads first brings its open orders up to what the broker has. A closed order that was read to its end
is never asked about again. Two commands may run at once: each writes only if what it read still stands, or decides anew.
