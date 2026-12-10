# Ubuntu image to build and test Paw's Linux version from a Mac (Tauri can't
# cross-compile Linux from macOS). Used by build.sh here.
ARG UBUNTU=22.04
FROM ubuntu:${UBUNTU}

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential curl wget file ca-certificates git pkg-config xz-utils \
      libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
      libdbus-1-dev bubblewrap dbus dbus-x11 xvfb xauth gnome-keyring libsecret-tools libnotify-bin desktop-file-utils \
    && rm -rf /var/lib/apt/lists/*

# A normal user: the sandbox is tested as one (bubblewrap without root).
RUN useradd -m -s /bin/bash paw
USER paw
WORKDIR /home/paw

RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
ENV PATH=/home/paw/.cargo/bin:/home/paw/node/bin:$PATH

# The Tauri CLI (for the .deb), from npm like the release workflow.
RUN arch=$(uname -m | sed 's/x86_64/x64/;s/aarch64/arm64/') \
    && curl -sSfL https://nodejs.org/dist/v20.18.1/node-v20.18.1-linux-$arch.tar.xz | tar -xJ \
    && mv node-v20.18.1-linux-$arch node \
    && npm install -g @tauri-apps/cli@2
