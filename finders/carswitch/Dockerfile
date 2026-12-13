# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build carswitch
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p carswitch \
    && cp target/release/carswitch /usr/local/bin/carswitch

FROM debian:trixie-slim
# the browser is the door: carswitch.com challenges a plain client (§8)
RUN apt-get update \
    && apt-get install -y --no-install-recommends chromium ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 carswitch \
    && mkdir /data \
    && chown carswitch /data
COPY --from=build /usr/local/bin/carswitch /usr/local/bin/carswitch
USER carswitch
ENV CARSWITCH_CHROME=/usr/bin/chromium \
    CARSWITCH_DATABASE=/data/answers.sqlite
VOLUME /data
ENTRYPOINT ["carswitch"]
