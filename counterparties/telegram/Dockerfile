# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build telegram
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p telegram \
    && cp target/release/telegram /usr/local/bin/telegram

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 telegram \
    && mkdir /data \
    && chown telegram /data
COPY --from=build /usr/local/bin/telegram /usr/local/bin/telegram
USER telegram
# the session in /data is the account itself (README §3): the volume is as secret as telegram.toml
ENV TELEGRAM_CONFIG=/etc/telegram/telegram.toml \
    TELEGRAM_SESSION=/data/telegram.session \
    TELEGRAM_DATABASE=/data/telegram.db
VOLUME /data
ENTRYPOINT ["telegram"]
