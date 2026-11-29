# Built from the repository root: docker build -f connect/Dockerfile .
# What goes into the build is connect/Dockerfile.dockerignore's.
FROM rust:1-slim-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake gcc g++ make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/flaq-proto crates/flaq-proto
COPY crates/flaq-i18n crates/flaq-i18n
# The translations, built into the binary (docs/TRANSLATING.md).
COPY locale locale
COPY connect connect
# The console's stylesheets, fonts, icons and some of its scripts are the server's own.
COPY server/flaq/icons.py server/flaq/icons.py
COPY server/flaq/static server/flaq/static
RUN sed -i 's|^members = .*|members = ["crates/flaq-proto", "crates/flaq-i18n", "connect"]|' Cargo.toml
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p flaq-connect && cp target/release/flaq-connect /flaq-connect

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 flaq && mkdir /data && chown flaq /data
COPY --from=build /flaq-connect /usr/local/bin/flaq-connect
USER flaq
VOLUME /data
# The API (TCP) and gates' control connections (UDP); docs/CONNECT.md#running-a-connect.
EXPOSE 443/tcp 443/udp
CMD ["flaq-connect"]
