# The built-in designer's tools (devagentics: images::DESIGN_DOCKERFILE).
# Built once per machine on the user's rootless Docker, tagged by this file's
# hash: changing a line here builds a new image.
#
# Its containers run like any worker's: no network, a read-only root, every
# capability dropped, a writable /scratch. Caches and Chromium's profile live
# in /scratch.
FROM debian:bookworm-slim

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      python3 python3-pil python3-numpy python3-cairosvg \
      imagemagick chromium \
      fonts-dejavu fonts-liberation fonts-noto-core fonts-noto-color-emoji \
      ca-certificates \
 && rm -rf /var/lib/apt/lists/*

# render-html PAGE.html OUT.png [WIDTHxHEIGHT]: a page or SVG as a picture.
# No sandbox: the container drops every capability Chromium's needs, and is
# the sandbox itself.
RUN printf '%s\n' \
  '#!/bin/sh' \
  'set -eu' \
  'size="${3:-1600x900}"' \
  'exec chromium --headless=new --no-sandbox --disable-gpu --hide-scrollbars \' \
  '  --user-data-dir="${TMPDIR:-/scratch}/.chromium" \' \
  '  --window-size="${size%x*},${size#*x}" --screenshot="$2" "file://$(realpath "$1")"' \
  > /usr/local/bin/render-html \
 && chmod 755 /usr/local/bin/render-html

ENV HOME=/scratch \
    XDG_CACHE_HOME=/scratch/.cache \
    XDG_CONFIG_HOME=/scratch/.config
