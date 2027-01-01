# syntax=docker/dockerfile:1

# Multi-stage Dockerfile for AyoBantu (ayobantu-server) using cargo-chef caching.
# Build from repository root:
#   docker build -f infra/Dockerfile -t ayobantu-server:latest .

FROM lukemathwalker/cargo-chef:latest-rust-1-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release --locked --bin ayobantu-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 ayobantu \
    && useradd --uid 10001 --gid ayobantu --shell /usr/sbin/nologin --create-home ayobantu

WORKDIR /app

COPY --from=builder /app/target/release/ayobantu-server /usr/local/bin/ayobantu-server
COPY --from=builder --chown=ayobantu:ayobantu /app/crates/web/static /app/crates/web/static

USER ayobantu:ayobantu

ENV APP_HOST=0.0.0.0 \
    APP_PORT=8080

EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/ayobantu-server"]
