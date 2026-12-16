# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build amazon
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p amazon \
    && cp target/release/amazon /usr/local/bin/amazon

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 amazon \
    && mkdir /data \
    && chown amazon /data
COPY --from=build /usr/local/bin/amazon /usr/local/bin/amazon
USER amazon
ENV AMAZON_CONFIG=/etc/amazon/amazon.toml \
    AMAZON_DATABASE=/data/amazon.db \
    AMAZON_COOKIES=/data/amazon-cookies.json
VOLUME /data
ENTRYPOINT ["amazon"]
