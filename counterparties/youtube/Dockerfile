# Built from the repository root, which holds the workspace's Cargo.lock:
#   docker compose -f infra/compose.yaml build youtube
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
# every image builds in the workspace's one target cache: built together, they take turns and share it
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p youtube \
    && cp target/release/youtube /usr/local/bin/youtube

# yt-dlp is Python, and keeps up with YouTube's changes in its releases: each build takes the latest. The Debian under
# this image is the build's, so the binary finds the same glibc
FROM python:3.13-slim-trixie
RUN pip install --no-cache-dir --root-user-action=ignore 'yt-dlp[default]' \
    && useradd --system --uid 10001 youtube
COPY --from=build /usr/local/bin/youtube /usr/local/bin/youtube
USER youtube
ENV YOUTUBE_CONFIG=/etc/youtube/youtube.toml
ENTRYPOINT ["youtube"]
