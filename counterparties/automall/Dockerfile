# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build automall
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p automall \
    && cp target/release/automall /usr/local/bin/automall

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 automall \
    && mkdir /data \
    && chown automall /data
COPY --from=build /usr/local/bin/automall /usr/local/bin/automall
USER automall
ENV AUTOMALL_CONFIG=/etc/automall/automall.toml \
    AUTOMALL_DATABASE=/data/automall.db
VOLUME /data
ENTRYPOINT ["automall"]
