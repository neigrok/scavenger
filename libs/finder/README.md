# The finders' library

What every finder does the same way, against the broker ([order-broker.md](../../docs/order-broker.md)). A finder
brings what only it knows: how to read an order, how to look through its place, and where its answers are kept.

```rust
// reads an order: yes with a query, or no with a reason
trait Judge<Q> {
    fn brings(&self) -> Wanted;
    async fn judge(&self, order: &Order) -> Result<Answer<Q>, JudgeError>;
}

// looks through all its place has for an order now, and gives the courier each thing as it is found
trait Look<Q, S> {
    async fn look(
        &self,
        order: &OpenOrder<Q>,
        seen: &mut S,
        courier: &mut Courier<'_>,
    ) -> Result<Again, LookError>;
}

// the answers it gave, kept before they are sent
trait Answers<Q> { … }
```

## An order, from offer to end

The **desk** (`desk.rs`) sees each order through on its own, side by side with the rest. No order waits for another:
one whose look takes minutes keeps none from being answered.

1. **Offered.** The follower registers, then follows the log. When the broker no longer knows its cursor it registers
   again and takes the offers as they stand: an order it held that is no longer offered has ended.
2. **Answered.** An order for what the finder never brings, a market or a report where it brings things on offer, is
   answered no, unread. Any other is read by its judge once. The answer is kept, then sent; a kept answer is sent
   again as it was, never read again, since an answer is final. A finder that reads its orders without a model keeps
   none (`NoneKept`): judged again, an order gets the same answer.
3. **Looked for.** After a yes, the finder's look goes through all its place has. The first time one gets to the end,
   the finder says so (`POST /orders/{id}/looked`), and the log has `looked through` with the seconds since the order
   was published.
4. **Looked for again**, when the look says so: `After` a while, `OnNews` of what the finder keeps of its place, or
   `Never`.
5. **Ended.** Its work is dropped wherever it stands.

What fails is tried again after 5 seconds, 15, a minute, 5 minutes, and then every 10 minutes: an answer, or a look that
returned a `LookError` because something couldn't be read or delivered. What such a look did find is delivered already.

Everything a finder does is a future that can be dropped at any await, so ending an order or stopping the finder needs
no flag and no goodbye. `stop::asked()` waits for the signal; nothing has to be finished then.

## The courier

The **courier** (`courier.rs`) brings one order its things. A thing has a name, with whatever makes it new again: `noon:…`
at its price, say. `holds(name)` says if the order has it, which saves reading its page. `deliver(name, parcel)` reserves
a slot, uploads the parcel's files and makes it ready, once for each name:

- what the order holds is read from the broker's slots when the order is taken, so a restart repeats nothing;
- the reservation's id comes from the order and the name, so a delivery cut off halfway goes on in its own slot;
- one made, though the broker's answer was lost, is found made.

A slot whose thing is gone by then stays open, and the broker expires it when the order ends.

## What a look remembers

`S` is the look's own memory of one order, empty when the order is taken and dropped with it: prices already told,
listings already found. Nothing about one order can leak into another.

A finder that mirrors its place keeps the mirror beside the desk, in a loop of its own, and tells its looks when there
is news. A look listens **before** it reads the mirror, so a change that comes meanwhile starts the next look.

## Asking a site politely

Looks share the site, so they take turns at it, request by request (`libs/web`'s `Limiter`). The client names what is
more pressing. A search comes before pages: it is all a new order has to go by, and behind another order's pages it
would wait until that order is through.

## A new finder

A crate for each of `domain`, `actions`, `site`, `reader`, `store` and `app`; noon's is the plainest to start from. Its
`app/src/serve.rs` puts a `Judge`, a `Look`, the `Answers` and the `Api` into a `Desk` and runs it until it is stopped.
`finder::testing` has a broker in memory for its tests.
