# rust:1.100.1-trixie; Dependabot updates the tag and digest together.
FROM rust:1.100.1-trixie@sha256:d8efef4176c256ac3b3a94cb964ce570e37906df5a818b4e8a0993a886b5932f AS builder

# Bootstrap the pinned compiler until the corresponding official image is available.
RUN rustup toolchain install 1.101.0 --profile minimal --no-self-update
WORKDIR /workspace
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY crates ./crates
COPY vendor ./vendor
COPY examples ./examples
COPY benches ./benches
COPY install.sh install.ps1 ./

ARG CARGO_BUILD_JOBS=4
RUN cargo +1.101.0 build --locked --release

# debian:trixie-slim; Dependabot updates the tag and digest together.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
      ca-certificates=20250419+deb13u1 \
      curl=8.14.1-2+deb13u7 \
      libpcre2-8-0=10.46-1~deb13u3 \
    && rm -rf /var/lib/apt/lists/*

RUN useradd --create-home --uid 10001 prodex \
    && mkdir -p /var/lib/prodex /var/log/prodex \
    && chown -R prodex:prodex /var/lib/prodex /var/log/prodex

COPY --from=builder /workspace/target/release/prodex /usr/local/bin/prodex

ENV PRODEX_HOME=/var/lib/prodex
ENV PRODEX_RUNTIME_LOG_DIR=/var/log/prodex

USER prodex
# This image runs a CLI command; it does not start an HTTP service by default.
HEALTHCHECK NONE

ENTRYPOINT ["/usr/local/bin/prodex"]
CMD ["--help"]
