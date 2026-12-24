.PHONY: all build run check test fmt fmt-check clippy clean

all: check test

build:
	cargo build

run:
	cargo run -p bondsync-cli -- $(ARGS)

check:
	cargo check --all-targets

test:
	cargo test

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

clippy:
	cargo clippy --all-targets -- -D warnings

clean:
	cargo clean
