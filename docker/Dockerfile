# syntax=docker/dockerfile:1
#
# Builds one Rust service from the workspace into a slim runtime image:
#   docker build -f docker/Dockerfile --build-arg SERVICE_NAME=api_service \
#     --build-arg GIT_SHA="$(git rev-parse HEAD)" .
#
# Keep the Rust version in step with the toolchain developers use (`rustc -V`).

FROM rust:1.97-slim-trixie AS builder
ARG SERVICE_NAME
# The commit being built, shown in Settings' About section. Optional: a hex
# hash or nothing. `cargo build` reads it through `option_env!`.
ARG GIT_SHA

# Queries are checked against the committed `.sqlx/` cache; the build has no
# database to ask.
ENV SQLX_OFFLINE=true
WORKDIR /app

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=shared \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=shared \
    --mount=type=cache,target=/app/target,id=gyre-rust-target-release,sharing=locked \
    cargo build --locked --release --bin "${SERVICE_NAME}" \
    && cp "/app/target/release/${SERVICE_NAME}" /app/svc

FROM debian:trixie-slim AS runner

# Every package at its latest security release, then ca-certificates for TLS
# to the database and curl for the compose healthcheck. Rebuild with
# `--pull` to start from the newest base image as well.
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

COPY --chmod=755 --from=builder /app/svc /app/svc

# Run unprivileged.
USER 10001:10001

ENV HOST=0.0.0.0 \
    PORT=8080 \
    LOG_FORMAT=json
EXPOSE 8080

ENTRYPOINT ["/app/svc"]
