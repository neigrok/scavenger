# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build cars24
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p cars24 \
    && cp target/release/cars24 /usr/local/bin/cars24

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 cars24 \
    && mkdir /data \
    && chown cars24 /data
COPY --from=build /usr/local/bin/cars24 /usr/local/bin/cars24
USER cars24
ENV CARS24_CONFIG=/etc/cars24/cars24.toml \
    CARS24_DATABASE=/data/cars24.db
VOLUME /data
ENTRYPOINT ["cars24"]
