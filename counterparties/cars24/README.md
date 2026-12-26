# Cars24 counterparty

Takes orders for used cars and looks for them on cars24.ae, which sells its own cars and private sellers'.

- **Reading the site**: its public pages over plain HTTP. The whole stock is read page by page every
  `walk_every_minutes`; past the last page the site answers 410. A car's own page is read before it is delivered. No
  browser is needed.
- **What is offered**: cars on sale and those coming soon, which say so.
- **Private sellers**: their ads carry Cars24's own warranty fields too, so for them the warranty is left out.

`site/` knows cars24.ae, and `app/` wires it to `libs/used-cars`, which reads orders, keeps answers and looks through the
stock. Settings are in `cars24.example.toml`; how to run it is in [infra/RUNBOOK.md](../../infra/RUNBOOK.md).
