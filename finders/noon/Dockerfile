# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build noon
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
# the road presents Chrome's TLS, which is BoringSSL's: cmake and clang build it, and bindgen reads its headers
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential cmake perl pkg-config libclang-dev clang git \
    && rm -rf /var/lib/apt/lists/*
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p noon \
    && cp target/release/noon /usr/local/bin/noon

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 noon \
    && mkdir /data \
    && chown noon /data
COPY --from=build /usr/local/bin/noon /usr/local/bin/noon
USER noon
ENV NOON_CONFIG=/etc/noon/noon.toml \
    NOON_DATABASE=/data/noon.db \
    NOON_COOKIES=/data/noon-cookies.json
VOLUME /data
ENTRYPOINT ["noon"]
