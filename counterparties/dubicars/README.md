# DubiCars counterparty

Takes orders for used cars and looks for them on dubicars.com.

- **Reading the site**: its stock pages (`/uae/used?page=N`) and each ad's own page. A plain client meets a Cloudflare
  challenge past the first pages; presenting Chrome's TLS, HTTP/2 settings and headers passes it without a browser or
  captcha. Every request still carries the `[access]` headers, and a challenge still ends the walk. At most one request
  a second.
- **All of the stock**: on 2026-12-26 the site counted 25,798 cars at 30 a page, but links only to page 332, some 10,000
  cars; pages past 332 serve page 1 again. A feed or an API would be better for both sides, and would take the place of
  `stock_page.rs`.
- **What is offered**: cars with a price, sold in the UAE. Left out are cars priced on request, and those DubiCars marks
  "Export Only" or "For export". The parsers were written from pages read on 2026-12-26.

## Turning it on

1. Fill in `dubicars.toml` from `dubicars.example.toml`, with `llm_key` and `[access]` (an empty table if no headers
   were agreed), and add the client `dubicars` to `infra/clients.toml`.
2. `cargo run -p dubicars -- --sample /tmp/dubicars.html` asks for one page, says whether the site lets the client in,
   and keeps it.
3. Build, restart the broker so it knows the client, and start it: `docker compose -f infra/compose.yaml up -d --build
   dubicars`. The first walk takes some six minutes, and orders are answered after it.
