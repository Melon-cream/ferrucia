FROM rust:1-bookworm AS builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY Cargo.toml Cargo.lock build.rs LICENSE.md docs/NOTICE.md ./
COPY src ./src
COPY database ./database
COPY resources ./resources
COPY public ./public

# BuildKit cache mounts keep the cargo registry and incremental target across
# image builds so app-only changes rebuild in seconds. Cache mounts are outside
# the stage filesystem, so the binary is copied out of the mount inside the same
# RUN before COPY --from can pick it up.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release && cp -f /app/target/release/ferrucia /app/ferrucia

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home --shell /usr/sbin/nologin app

WORKDIR /app

COPY --from=builder /app/ferrucia /usr/local/bin/ferrucia
COPY --from=builder /app/public ./public
COPY --from=builder /app/resources ./resources
COPY --from=builder /app/LICENSE.md ./LICENSE.md
COPY --from=builder /app/NOTICE.md ./NOTICE.md

RUN mkdir -p storage/app storage/logs /data/logs \
    && chown -R 1000:1000 /app /data

ENV APP_ENV=production \
    APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=3000 \
    DATABASE_URL=sqlite:///data/ferrucia-client.db?mode=rwc \
    LOG_DIR=/data/logs

USER 1000:1000

EXPOSE 3000

CMD ["/bin/sh", "-c", "/usr/local/bin/ferrucia migrate --force && exec /usr/local/bin/ferrucia"]
