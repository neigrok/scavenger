# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker build -f finders/telegram/Dockerfile -t scavenger-telegram .
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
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
ENV TELEGRAM_CONFIG=/config/telegram.toml \
    TELEGRAM_SESSION=/data/telegram.session \
    TELEGRAM_DATABASE=/data/telegram.db
VOLUME /data
ENTRYPOINT ["telegram"]
