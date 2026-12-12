# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml --profile soak build soak
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p contract \
    && cp target/release/contract /usr/local/bin/contract

FROM debian:trixie-slim
RUN useradd --system --uid 10002 contract
COPY --from=build /usr/local/bin/contract /usr/local/bin/contract
USER contract
ENTRYPOINT ["contract"]
