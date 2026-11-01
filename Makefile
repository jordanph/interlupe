.PHONY: test rust-check rust-lab lab docker pi fixtures

rust-check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

rust-lab:
	python3 tools/run_lab.py --implementation rust --output artifacts/rust

test:
	python3 -m unittest discover -s tests -v

lab:
	./test-sync.sh local

docker:
	./test-sync.sh docker

pi:
	BACKEND=gstreamer ./test-sync.sh pi

fixtures:
	python3 tools/media.py generate media
