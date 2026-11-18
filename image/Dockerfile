FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    bc binutils build-essential ca-certificates cmake cpio file git libncurses-dev \
    patch perl python3 rsync unzip wget which xz-utils && rm -rf /var/lib/apt/lists/*
