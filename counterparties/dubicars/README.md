# DubiCars counterparty

Takes orders for used cars and looks for them on dubicars.com. **It is off until the site agrees to be read**: on
2026-12-26 an ordinary page opened, and page 859 of the stock answered with a Cloudflare challenge. A challenge is never
got past: it ends the walk, and says so.

## What to agree on

- **How it is known**: a header with a secret, a user agent, or the address it asks from. Any of them fits `[access]`.
- **What it may read**: `/uae/used?page=N` and the ads' own pages; at most one request a second.
- **All of the stock**: on 2026-12-26 the site counted 25,798 cars at 30 a page, but linked only to page 332, some 10,000
  cars. A feed or an API would be better for both sides, and would take the place of `stock_page.rs`.

## Turning it on

1. Fill in `dubicars.toml` from `dubicars.example.toml`, with `[access]`, and add the client `dubicars` to
   `infra/clients.toml`.
2. `cargo run -p dubicars -- --sample /tmp/dubicars.html` asks for one page, and says whether the site lets it in.
3. Build, restart the broker so it knows the client, and start it:
   `docker compose -f infra/compose.yaml --profile agreed up -d --build dubicars`. The first walk takes some six minutes, and orders are answered after it.

## What is offered

Cars with a price, sold in the UAE. Left out are cars priced on request, and those DubiCars marks "Export Only" or "For
export". The parsers were written from pages read on 2026-12-26.
