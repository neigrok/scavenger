# Automall counterparty

Takes orders for used cars and looks for them on automall.ae, a dealer's own stock.

- **Reading the site**: its JSON API, as its own pages do, with the guest token it gives anybody. The whole stock is read
  every `walk_every_minutes`; a car's own record is read before it is delivered. No browser is needed.
- **What is offered**: cars free to buy. A reserved car is left out, and so is a van sold only to who holds a trade
  licence.
- **What it doesn't say**: where a car stands is a code the site doesn't explain, so a city is a caveat and never a filter.

`site/` knows automall.ae, and `app/` wires it to `libs/used-cars`, which reads orders, keeps answers and looks through the
stock. Settings are in `automall.example.toml`; how to run it is in [infra/RUNBOOK.md](../../infra/RUNBOOK.md).
