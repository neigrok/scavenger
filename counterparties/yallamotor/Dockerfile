# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build yallamotor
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
    cargo build --release --locked -p yallamotor \
    && cp target/release/yallamotor /usr/local/bin/yallamotor

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 yallamotor \
    && mkdir /data \
    && chown yallamotor /data
COPY --from=build /usr/local/bin/yallamotor /usr/local/bin/yallamotor
USER yallamotor
ENV YALLAMOTOR_CONFIG=/etc/yallamotor/yallamotor.toml \
    YALLAMOTOR_DATABASE=/data/yallamotor.db
VOLUME /data
ENTRYPOINT ["yallamotor"]
