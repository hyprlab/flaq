# Built from the repository root: docker build -f relay/Dockerfile .
# What goes into the build is relay/Dockerfile.dockerignore's.
FROM rust:1-slim-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake gcc g++ make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/flaq-proto crates/flaq-proto
COPY relay relay
RUN sed -i 's|^members = .*|members = ["crates/flaq-proto", "relay"]|' Cargo.toml
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p flaq-relay && cp target/release/flaq-relay /flaq-relay

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 flaq && mkdir /data && chown flaq /data
COPY --from=build /flaq-relay /usr/local/bin/flaq-relay
USER flaq
VOLUME /data
# Gates' tunnels, and the ports given to gates; docs/CONNECT.md#running-a-relay.
EXPOSE 7443/udp 40000-40999/udp
CMD ["flaq-relay"]
