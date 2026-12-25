# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build coordinator
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p coordinator \
    && cp target/release/coordinator /usr/local/bin/coordinator

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 coordinator \
    && mkdir /data \
    && chown coordinator /data
COPY --from=build /usr/local/bin/coordinator /usr/local/bin/coordinator
USER coordinator
ENV COORDINATOR_CONFIG=/etc/coordinator/coordinator.toml \
    COORDINATOR_DATABASE=/data/coordinator.db \
    COORDINATOR_LISTEN=0.0.0.0:7703
VOLUME /data
EXPOSE 7703
ENTRYPOINT ["coordinator"]
