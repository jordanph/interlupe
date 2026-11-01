.PHONY: test rust-check rust-lab rust-decode rust-decode-build lab docker pi fixtures
.DEFAULT_GOAL := test

rust-decode-build:
	docker build -f dev/Dockerfile -t video-sync-rust .

rust-decode: rust-decode-build
	mkdir -p artifacts/rust-decode
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media:ro" video-sync-rust /usr/local/libexec/video-sync-decode-tests --ignored
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media:ro" -v "$(CURDIR)/artifacts/rust-decode:/artifacts" video-sync-rust

rust-check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

rust-lab:
	python3 tools/run_lab.py --output artifacts/rust

test: rust-check
	python3 -m unittest discover -s tests -v

lab:
	./test-sync.sh local

docker:
	./test-sync.sh docker

pi:
	./test-sync.sh pi

fixtures:
	python3 tools/media.py generate media
