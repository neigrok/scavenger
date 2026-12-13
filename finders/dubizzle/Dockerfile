# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build dubizzle
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p dubizzle \
    && cp target/release/dubizzle /usr/local/bin/dubizzle

FROM debian:trixie-slim
# the browser is the door: dubizzle.com challenges a plain client (§5)
RUN apt-get update \
    && apt-get install -y --no-install-recommends chromium ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 dubizzle \
    && mkdir /data \
    && chown dubizzle /data
COPY --from=build /usr/local/bin/dubizzle /usr/local/bin/dubizzle
USER dubizzle
ENV DUBIZZLE_CONFIG=/etc/dubizzle/dubizzle.toml \
    DUBIZZLE_CHROME=/usr/bin/chromium \
    DUBIZZLE_DATABASE=/data/dubizzle.db
VOLUME /data
ENTRYPOINT ["dubizzle"]
