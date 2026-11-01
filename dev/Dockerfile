FROM debian:bookworm-slim
ENV DEBIAN_FRONTEND=noninteractive PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1
RUN apt-get update && apt-get install -y --no-install-recommends \
    python3 python3-gi gir1.2-gstreamer-1.0 gstreamer1.0-tools \
    gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
    gstreamer1.0-plugins-bad gstreamer1.0-libav ffmpeg iproute2 \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY videosync /app/videosync
COPY tools /app/tools
COPY dev/netem.sh /app/dev/netem.sh
ENTRYPOINT ["/app/dev/netem.sh"]
