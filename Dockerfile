FROM rust:slim-bookworm AS builder
WORKDIR /app
COPY . .
RUN cargo build --release --package server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app

COPY --from=builder /app/target/release/server /app/server
COPY --from=builder /app/client/dist /app/client/dist

ENV BIND_ADDR=0.0.0.0:10000

CMD ["/app/server"]

