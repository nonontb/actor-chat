# Binary built on the host with:
#   cargo build --release --bin server
# then the image is assembled with:
#   docker compose build   (or docker build .)

FROM debian:bookworm-slim

RUN apt-get update \
 && apt-get install -y ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY target/release/server   ./server
COPY migrations/              migrations/

RUN mkdir -p /data

EXPOSE 8888

CMD ["./server"]
