.PHONY: test rust-check rust-lab rust-decode rust-decode-build lab docker pi fixtures hardware-build hardware-deploy hardware-test hardware-display hardware-pair hardware-service-render hardware-service-stage hardware-service-install hardware-service-status hardware-service-stop hardware-recovery
.DEFAULT_GOAL := test

.PHONY: boot-image boot-image-pi4
boot-image:
	sh tools/boot-image.sh

boot-image-pi4:
	sh tools/boot-image.sh pi4

rust-decode-build:
	docker build -f dev/docker/Dockerfile -t video-sync-rust .

rust-decode: rust-decode-build
	mkdir -p artifacts/rust-decode
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media" video-sync-rust python3 dev/media.py generate media --codec hevc --skip-existing
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media:ro" video-sync-rust /usr/local/libexec/video-sync-decode-tests --ignored
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media:ro" video-sync-rust /usr/local/libexec/video-sync-backend-tests --ignored
	docker run --rm --user "$$(id -u):$$(id -g)" -v "$(CURDIR)/media:/app/media:ro" -v "$(CURDIR)/artifacts/rust-decode:/artifacts" video-sync-rust

rust-check:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

rust-lab: lab

test: rust-check
	python3 -m unittest discover -s tests -v

lab:
	./test-sync.sh local

docker:
	./test-sync.sh docker

pi:
	./test-sync.sh pi

fixtures:
	python3 dev/media.py generate media

hardware-build:
	sh dev/hardware/pi-rust.sh build

hardware-deploy:
	sh dev/hardware/pi-rust.sh deploy "$(HOST)"

hardware-test:
	sh dev/hardware/pi-rust.sh smoke "$(HOST)"

hardware-display:
	sh dev/hardware/pi-rust.sh display "$(HOST)"

# Two physical Pis; existing releases/media, hardware decode only.
hardware-pair:
	python3 dev/hardware/pi_pair.py --host-a "$(HOST_A)" --host-b "$(HOST_B)" --duration "$(or $(DURATION),300)"

# Render reviewable units, or install/enable them on an explicitly named Pi.
SERVICE_ARGS ?=
hardware-service-render:
	python3 dev/hardware/pi_service.py render $(SERVICE_ARGS)

hardware-service-install:
	python3 dev/hardware/pi_service.py install --host "$(HOST)" $(SERVICE_ARGS)

hardware-service-status:
	python3 dev/hardware/pi_service.py status --host "$(HOST)" $(SERVICE_ARGS)

hardware-service-stop:
	python3 dev/hardware/pi_service.py stop --host "$(HOST)" $(SERVICE_ARGS)

hardware-service-stage:
	python3 dev/hardware/pi_service.py stage --host "$(HOST)" $(SERVICE_ARGS)

# Bounded hardware-decode restart/rejoin test; no sudo or display requirement.
hardware-recovery:
	python3 dev/hardware/pi_recovery.py --host-a "$(HOST_A)" --host-b "$(HOST_B)"

.PHONY: clean clean-dev clean-website clean-all
clean:
	python3 dev/clean.py builds

clean-dev:
	python3 dev/clean.py development

clean-website:
	python3 dev/clean.py website

clean-all: clean clean-dev clean-website

.PHONY: developer-build developer-deploy developer-logs developer-export
developer-build:
	IMAGE_EXPORT_DIR=artifacts/developer sh tools/boot-image.sh zero2w player

developer-deploy developer-logs developer-export:
	sh tools/developer.sh "$(@:developer-%=%)" $(HOSTS)

.PHONY: capture-list capture-snapshot capture-record hardware-qa
target/hdmi-capture: dev/hardware/capture.swift dev/hardware/capture.plist
	mkdir -p target
	swiftc -O -module-cache-path target/swift-cache $< -o $@ \
		-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker dev/hardware/capture.plist

capture-list: target/hdmi-capture
	./target/hdmi-capture list

capture-snapshot capture-record hardware-qa: target/hdmi-capture
	python3 dev/hardware/hdmi.py $@ --duration "$(or $(DURATION),10)"
