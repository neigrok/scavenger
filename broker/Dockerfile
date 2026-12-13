# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build broker
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p broker \
    && cp target/release/broker /usr/local/bin/broker

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 broker \
    && mkdir /data \
    && chown broker /data
COPY --from=build /usr/local/bin/broker /usr/local/bin/broker
USER broker
ENV BROKER_LISTEN=0.0.0.0:7700
VOLUME /data
EXPOSE 7700
ENTRYPOINT ["broker"]
