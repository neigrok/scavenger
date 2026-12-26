# YallaMotor counterparty

Will take orders for used cars on yallamotor.com. **Only the way in is here**: on 2026-12-26 the site answered its first
request with a Cloudflare challenge, so none of its pages has been read, and a parser would be a guess. A challenge is
never got past.

## What to agree on

- **How it is known**: a header with a secret, a user agent, or the address it asks from. Any of them fits `[access]`.
- **What it may read**: the stock's pages and the ads' own, at a pace the site names. A feed or an API would be better.

## Next

1. Fill in `yallamotor.toml` from `yallamotor.example.toml`, with `[access]`.
2. `cargo run -p yallamotor -- --sample /tmp/yallamotor.html` asks for one page, says whether the site lets it in, and
   keeps it.
3. Write `site/` from that page as a `Stock`, the way [dubicars](../dubicars/README.md) is, and run it with
   `used_cars::serving::serve`; then add its Dockerfile, its client and its service.
