# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build openweb
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p openweb \
    && cp target/release/openweb /usr/local/bin/openweb

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 openweb
COPY --from=build /usr/local/bin/openweb /usr/local/bin/openweb
USER openweb
ENV OPENWEB_CONFIG=/etc/openweb/openweb.toml
ENTRYPOINT ["openweb"]
