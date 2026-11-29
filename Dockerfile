# syntax=docker/dockerfile:1

FROM rust:1.100-bookworm AS builder

WORKDIR /app

COPY . .

# The official image already carries the pinned toolchain; removing the
# toolchain file avoids downloading extra IDE components inside the build.
RUN rm -f rust-toolchain.toml \
    && cargo build --release --locked -p api-server

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --no-create-home --uid 10001 --user-group app

COPY --from=builder /app/target/release/api-server /usr/local/bin/api-server

USER app

ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3000/readyz || exit 1

ENTRYPOINT ["/usr/local/bin/api-server"]
