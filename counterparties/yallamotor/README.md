# YallaMotor counterparty

Takes orders for used cars and looks for them on yallamotor.com.

- **Reading the site**: its stock pages (`/used-cars?page=N`, 22 cars a page) and each ad's own page, with the page's
  schema.org record and its rendered description, highlights and features. A plain client meets a Cloudflare challenge;
  presenting Chrome's TLS, HTTP/2 settings and headers passes it without a browser or captcha. Every request carries
  the `[access]` headers, and a challenge still ends the walk. At most one request a second.
- **All of the stock**: on 2026-12-26 the site counted 33,682 cars over 1,531 pages; a first walk takes some 25 minutes.
  The pages move while they are read and the count changes, so a car may come twice and the last page may grow.
- **What is offered**: cars with a price, sold in the UAE. Left out are ads whose price the site hides. The parsers
  were written from pages read on 2026-12-26.

## Turning it on

1. Fill in `yallamotor.toml` from `yallamotor.example.toml`, with `llm_key` and `[access]` (an empty table if no headers
   were agreed), and add the client `yallamotor` to `infra/clients.toml`.
2. `cargo run -p yallamotor -- --sample /tmp/yallamotor.html` asks for one page, says whether the site lets the client
   in, and keeps it.
3. Build, restart the broker so it knows the client, and start it: `docker compose -f infra/compose.yaml up -d --build
   yallamotor`. The first walk takes some 25 minutes, and orders are answered after it.
