# Built from the repository root: docker build -f server/Dockerfile .

# The gate (gate/, docs/CONNECT.md), built from the workspace trimmed to what
# it needs. Same Debian release as the image below, so the same glibc.
FROM rust:1-slim-bookworm AS gate
RUN apt-get update && apt-get install -y --no-install-recommends cmake gcc g++ make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/flaq-proto crates/flaq-proto
COPY gate gate
RUN sed -i 's|^members = .*|members = ["crates/flaq-proto", "gate"]|' Cargo.toml
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p flaq-gate && cp target/release/flaq-gate /flaq-gate

# LiveKit, which carries calls' media (docs/ARCHITECTURE.md#calls): a pinned
# release, checked against its published digest.
FROM debian:bookworm-slim AS livekit
ARG LIVEKIT_VERSION=1.13.11
ARG LIVEKIT_SHA256_amd64=1e9ee90ca301e1842b2887fc77cb122759756a9c8aeb4334ee91de3325ec43fb
ARG LIVEKIT_SHA256_arm64=2af6ce091d6b3c79d1677f8ff1bbb91a8007f40b2325c059b52d38383c0830b6
ARG TARGETARCH=amd64
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
RUN set -e; \
    eval "sum=\$LIVEKIT_SHA256_${TARGETARCH}"; \
    curl -fsSL -o /lk.tgz "https://github.com/livekit/livekit/releases/download/v${LIVEKIT_VERSION}/livekit_${LIVEKIT_VERSION}_linux_${TARGETARCH}.tar.gz"; \
    echo "$sum  /lk.tgz" | sha256sum -c -; \
    tar -xzf /lk.tgz -C / livekit-server

FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    DATA_DIR=/data \
    FLASK_APP=flaq

WORKDIR /app

COPY server/requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

COPY server/flaq ./flaq
# The translations, read by flaq/i18n.py (docs/TRANSLATING.md).
COPY locale ./locale
COPY server/run.py server/gunicorn.conf.py server/start.sh LICENSE CHANGELOG.md ./
COPY --from=gate /flaq-gate /usr/local/bin/flaq-gate
COPY --from=livekit /livekit-server /usr/local/bin/livekit-server

RUN useradd --create-home --uid 1000 flaq \
    && mkdir -p /data \
    && chown -R flaq:flaq /data /app
USER flaq

VOLUME /data
# 8000: the API and the admin console. 7881 and 7882/udp: calls' media.
# 4433/udp: the apps, through Flaq Connect.
EXPOSE 8000 7881 7882/udp 4433/udp

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD python -c "import sys,urllib.request; sys.exit(0 if urllib.request.urlopen('http://127.0.0.1:8000/healthz', timeout=4).status == 200 else 1)"

# The gate beside gevent workers, as many as WEB_WORKERS when Redis carries
# events between them (start.sh, gunicorn.conf.py).
CMD ["./start.sh"]
