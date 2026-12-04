# Pass arguments to the app with ARGS, e.g.
#   make run ARGS="/path/to/project --run tests/"
ARGS ?=

.PHONY: run build build-release

run:
	cargo run --bin pytrine -- $(ARGS)

build:
	cargo build --bin pytrine

build-release:
	cargo build --release --bin pytrine
