# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build shopper
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p shopper \
    && cp target/release/shopper /usr/local/bin/shopper

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 shopper \
    && mkdir /data \
    && chown shopper /data
COPY --from=build /usr/local/bin/shopper /usr/local/bin/shopper
COPY --from=build /src/counterparties/shopper/skills /etc/shopper/skills
USER shopper
ENV SHOPPER_CONFIG=/etc/shopper/shopper.toml \
    SHOPPER_DATABASE=/data/shopper.db
VOLUME /data
ENTRYPOINT ["shopper"]
