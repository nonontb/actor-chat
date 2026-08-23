# Docker target architecture — override on the command line if needed:
#   make docker-build DOCKER_TARGET_ARCH=aarch64-unknown-linux-gnu
DOCKER_TARGET_ARCH ?= x86_64-unknown-linux-gnu

# Use `cross` for cross-compilation if available, plain cargo otherwise.
CARGO_BUILD := $(if $(shell command -v cross 2>/dev/null),cross,cargo)

# Use `docker` if available, fall back to `podman`.
DOCKER := $(if $(shell command -v docker 2>/dev/null),docker,podman)

.PHONY: setup check build run test coverage docker-build docker-up

# Bootstrap the database for sqlx compile-time query verification
setup:
	@mkdir -p db
	@sqlx database create --database-url sqlite:./db/blablah.db 2>/dev/null; \
	 sqlx migrate run --database-url sqlite:./db/blablah.db
	@echo "✓ Database ready at ./db/blablah.db"

check:
	cargo check

build:
	cargo build

test:
	cargo test --workspace

# Requires cargo-llvm-cov: cargo install cargo-llvm-cov
coverage:
	cargo llvm-cov --workspace --html
	@echo "✓ Report at target/llvm-cov/html/index.html"

run:
	$(if $(shell command -v sqlx 2>/dev/null),,$(error sqlx-cli not found — run `make setup` first?))
	cargo run -p server

# Build the server binary for DOCKER_TARGET_ARCH, then assemble the Docker image.
# Installs the target via rustup automatically if missing.
docker-build:
	rustup target add $(DOCKER_TARGET_ARCH)
	$(CARGO_BUILD) build --release --bin server --target $(DOCKER_TARGET_ARCH)
	cp target/$(DOCKER_TARGET_ARCH)/release/server target/release/server
	$(DOCKER) build -t actor-chat-server .

# Build image and start the server via docker-compose.
docker-up: docker-build
	$(DOCKER) compose up -d