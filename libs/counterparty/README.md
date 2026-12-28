# The counterparties' library

What every counterparty does the same way, against the broker ([order-broker.md](../../docs/order-broker.md)), in two
halves. `placing` publishes its own orders and schedules and reads what they bring: the log, findings and their files,
and who takes orders. `taking` answers the orders offered to it and looks for them; the rest of this page is about it.
A counterparty that takes orders brings what only it knows: how to read an order, how to look through its place, and
where its answers are kept.

```rust
// reads an order: yes with a query, or no with a reason
trait Judge<Q> {
    fn brings(&self) -> &'static [Wanted];
    async fn judge(&self, order: &Order) -> Result<Answer<Q>, JudgeError>;
}

// looks through all its place has for an order now, and gives the courier each thing as it is found
trait Look<Q, S> {
    async fn look(
        &self,
        order: &OpenOrder<Q>,
        seen: &mut S,
        courier: &Courier<'_>,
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
2. **Answered.** An order for what the counterparty never brings, a market or a report where it brings only things on offer,
   is answered no, unread. Any other is read by its judge once. The answer is kept, then sent; a kept answer is sent
   again as it was, never read again, since an answer is final. A counterparty that reads its orders without a model keeps
   none (`NoneKept`): judged again, an order gets the same answer. Every counterparty that writes reports reads a report
   order with the same judge, by its fields (`JudgeReportOrder`), and says only whom it listens to.
3. **Looked for.** After a yes, the counterparty's look goes through all its place has. The first time one gets to the end,
   the counterparty says so (`POST /orders/{id}/looked`), and the log has `looked through` with the seconds since the order
   was published. A look that goes on in parts, as research does in rounds, says `Underway` until its last: none of
   them is through, so the owner isn't told it looked until the work is done.
4. **Looked for again**, when the look says so: `After` a while, `Underway` after a while, `OnNews` of what the
   counterparty keeps of its place, or `Never`.
5. **Ended.** Its work is dropped wherever it stands, and what the counterparty placed in its service (`serves`,
   [order-broker.md](../../docs/order-broker.md) §5.3) is cancelled: every active order of its own whose served order it no
   longer holds. As it registers it does the same, for the ends it missed while away. A cancel that fails is tried again
   until the broker has it, since nobody else ends those orders.

What fails is tried again after 5 seconds, 15, a minute, 5 minutes, and then every 10 minutes: an answer, or a look that
returned a `LookError` because something couldn't be read or delivered. What such a look did find is delivered already.

What fails once is often over by the next try. A look that fails twice in a row, with none whole before it, is told to
the broker with its error (`looked`, with what it `missed`), so nobody waits for a place that keeps the counterparty out. It
is tried again all the same, and the first whole one is told as ever.

Everything a counterparty does is a future that can be dropped at any await, so ending an order or stopping the counterparty needs
no flag and no goodbye. `stop::asked()` waits for the signal; nothing has to be finished then.

## The courier

The **courier** (`courier.rs`) brings one order its things. A thing has a name, with whatever makes it new again: `noon:…`
at its price, say. `holds(name)` says if the order has it, which saves reading its page. `deliver(name, parcel)` reserves
a slot, uploads the parcel's files and makes it ready, once for each name. A look may have several on their way at once:

- what the order holds is read from the broker's slots when the order is taken, so a restart repeats nothing;
- the reservation's id comes from the order, the counterparty and the name, so a delivery cut off halfway goes on in its
  own slot, and another counterparty's thing of the same name, a report say, has a slot of its own;
- one made, though the broker's answer was lost, is found made.

### Nothing twice

Most of what a look finds was found before. A **fingerprint** (`counterparty_domain::fingerprint`) is a hash of what is seen
without fetching the thing: an ad's is made of all a list shows of it, a photo's of its address. A look goes from the top
down and stops where nothing changed:

1. `repeat(name, &fingerprint, now)` delivers the thing as it was delivered before, from what the broker has. Nothing is
   opened, downloaded or uploaded. `None` means it is new, or something the list shows changed, such as its price.
2. `photos(&urls, source)` gives a thing's photos for its parcel (`with_photos`): one the broker has isn't fetched, the
   rest are read from the `PhotoSource`, and one that can't be read is left out (`is_whole` says whether any was).

A parcel is given its fingerprint (`with_fingerprint`) only when it is whole and its page agrees with the list, on the
price at least: orders are matched against what the list shows. Without one, it is read again at the next look. What only
a page says, such as an edited description, waits until something the list shows changes too. The kind a fingerprint is
made with has a number: raise it when what the parcel holds changes, so nothing made the old way is repeated.

A slot whose thing is gone by then stays open, and the broker expires it when the order ends.

## A roll

An order of a schedule (`Order::is_recurring`) is told all its place lists for it before the things themselves:
`deliver_roll(&roll, looked_at)`, once for each order ([rolls.md](../../docs/rolls.md)). The refs in it are those the
things' own envelopes carry.

## A market

A counterparty that tells markets ([market-orders.md](../../docs/market-orders.md)) brings `Wanted::Market` beside things on
offer, and its query says which an order wants. Its look for a market reads the whole segment once, makes a
`counterparty_domain::market::Market` of it and delivers `Parcel::market(&market)` under the counterparty's own name, then looks no
more (`Again::Never`).

What every counterparty tells alike lives in `counterparty_domain::market`: a price in its currency and for its time, a line of at
most about 200 characters, every line while there are 300 or fewer and else the 100 cheapest and 200 spread evenly over
the rest, the header, and `market.txt` and `listings.jsonl` (written here, in `courier.rs`). A counterparty brings only what
it read: each listing's price, its line's parts, all it has of it in words, and whether its own page was opened; and,
where offers never end, as a chat's posts, since when they go back.

## What a look remembers

`S` is the look's own memory of one order, empty when the order is taken and dropped with it: prices already told,
listings already found. Nothing about one order can leak into another.

A counterparty that mirrors its place keeps the mirror beside the desk, in a loop of its own, and tells its looks when there
is news. A look listens **before** it reads the mirror, so a change that comes meanwhile starts the next look.

## Asking a site politely

A site has one pace for the whole counterparty, kept by its client (`libs/web`'s `Limiter`): no more than so many requests at
once, each a little after the one before. Every look goes through the same one, so two orders looked for at once load
the site no more than one does, and each gets its share.

- **A look brings its things side by side**, a few at a time: each is a future of its own that reads the page, fetches
  the photos and hands the parcel to the courier. How many of those a look has on the way only says how far ahead it
  queues; how many reach the site is the limiter's to say.
- **The most pressing goes first.** The client names what that is. A search comes before pages: it is all a new order has
  to go by, and behind another order's pages it would wait until that order is through.
- **A site that pushes back** is asked one thing at a time, with a pause that doubles up to a minute, until it answers
  again. Each time is logged: `the site challenges, so it is asked one at a time`.
- **A turn ends with the answer.** Nothing that waits for the broker, or for anything else, holds one.

| Site | At once | Apart |
|---|---|---|
| dubizzle.com | 4 | 250 ms |
| amazon.ae | 4 | 500 ms |
| noon.com | 2 | 500 ms |
| carswitch.com | 1 | 1 s |
| automall.ae | 2 | 500 ms |
| cars24.ae | 2 | 500 ms |
| dubicars.com | 1 | 1 s |
| yallamotor.com | 1 | 1 s |

## A new counterparty

A crate for each of `domain`, `actions`, `site`, `reader`, `store` and `app`; noon's is the plainest to start from. A site of used
cars that can be read whole needs only `site` and `app`, over `libs/used-cars`, as `cars24` does. Its
`app/src/serve.rs` puts a `Judge`, a `Look`, the `Answers` and the `Api` into a `Desk` and runs it until it is stopped.
`counterparty::taking::testing` has a broker in memory for its tests, as `counterparty::placing::testing` has for a
counterparty that places orders.
