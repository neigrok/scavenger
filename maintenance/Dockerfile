# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build maintenance
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p maintenance \
    && cp target/release/maintenance /usr/local/bin/maintenance

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 maintenance \
    && mkdir /data \
    && chown maintenance /data
COPY --from=build /usr/local/bin/maintenance /usr/local/bin/maintenance
USER maintenance
ENV MAINTENANCE_CONFIG=/etc/maintenance/maintenance.toml \
    MAINTENANCE_DATABASE=/data/maintenance.db \
    MAINTENANCE_LISTEN=0.0.0.0:7702
VOLUME /data
EXPOSE 7702
ENTRYPOINT ["maintenance"]
