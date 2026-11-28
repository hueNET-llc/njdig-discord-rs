FROM rust:1-alpine AS builder

RUN apk add --no-cache musl-dev

WORKDIR /app

COPY Cargo.toml ./
RUN mkdir -p src && \
    echo "fn main() {}" > src/main.rs && \
    cargo build --release && \
    rm -rf src

COPY src ./src
RUN touch src/main.rs && cargo build --release

FROM alpine:3.20

RUN apk add --no-cache ca-certificates tzdata

WORKDIR /data
COPY --from=builder /app/target/release/njdig-discord-rs /usr/local/bin/njdig-discord-rs

ENV RUST_LOG=info \
    SEEN_FILE=/data/seen_tickets.json \
    SCRAPE_INTERVAL=300

ENTRYPOINT ["/usr/local/bin/njdig-discord-rs"]
