FROM rust:1-bookworm AS build
RUN rustup component add clippy
RUN apt-get update && apt-get install -y --no-install-recommends \
    python3 pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tests/decode.rs ./tests/decode.rs
RUN cargo clippy --locked --features gstreamer --all-targets -- -D warnings \
    && cargo test --locked --features gstreamer \
    && cargo build --locked --release --features gstreamer \
    && cargo test --locked --features gstreamer --no-run --message-format=json > /tmp/test-artifacts.jsonl \
    && python3 -c 'import json, shutil; artifacts = [json.loads(line) for line in open("/tmp/test-artifacts.jsonl")]; [shutil.copy(a["executable"], "/tmp/" + ("backend-tests" if "lib" in a["target"]["kind"] else "decode-tests")) for a in artifacts if a.get("executable") and (a["target"]["name"] == "decode" or "lib" in a["target"]["kind"])]'

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    python3 ffmpeg iproute2 gstreamer1.0-tools gstreamer1.0-plugins-base \
    gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/target/release/video-sync /usr/local/bin/video-sync
COPY --from=build /tmp/decode-tests /usr/local/libexec/video-sync-decode-tests
COPY --from=build /tmp/backend-tests /usr/local/libexec/video-sync-backend-tests
COPY tools ./tools
COPY dev/netem.sh ./dev/netem.sh
ENTRYPOINT ["/app/dev/netem.sh"]
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 VIDEO_SYNC_TEST_BINARY=/usr/local/bin/video-sync XDG_CACHE_HOME=/tmp/video-sync-cache
CMD ["python3", "tools/run_lab.py", "--rust-binary", "/usr/local/bin/video-sync", "--backend", "gstreamer", "--output", "/artifacts"]
