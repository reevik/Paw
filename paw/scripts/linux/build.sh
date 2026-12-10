#!/bin/sh
# Builds and tests Paw's Linux version from a Mac, in an Ubuntu container
# (Docker, or Podman with PAW_DOCKER=podman).
#   build.sh test      Rust tests, then the sandbox checks (sandbox-check.sh)
#   build.sh package   the .deb and the .tar.gz, in paw/src-tauri/target/linux-dist
#   build.sh shell     a shell in the container
# UBUNTU=24.04 builds the image on Ubuntu 24.04 instead of 22.04.
# "Only these programs" needs Landlock, which Docker Desktop's kernel lacks:
# with Docker those checks fail closed; Podman's (Fedora) kernel has it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
docker=${PAW_DOCKER:-docker}
ubuntu=${UBUNTU:-22.04}
image=paw-linux:$ubuntu
$docker build -q --build-arg UBUNTU="$ubuntu" -t "$image" "$here" >/dev/null
tty=; [ -t 0 ] && tty=-it
run() {
  $docker run --rm $tty --security-opt seccomp=unconfined --security-opt apparmor=unconfined \
    -v "paw-target-$ubuntu:/target" -v "paw-cargo-$ubuntu:/home/paw/.cargo/registry" -v "$repo:/src" \
    -e CARGO_TARGET_DIR=/target -w /src/paw/src-tauri "$image" "$@"
}
# The volumes start out owned by root.
$docker run --rm --user root -v "paw-target-$ubuntu:/target" -v "paw-cargo-$ubuntu:/home/paw/.cargo/registry" "$image" \
  chown paw /target /home/paw/.cargo/registry
case "${1:-test}" in
  test) run sh -c 'cargo test && cargo build && /src/paw/scripts/linux/sandbox-check.sh /target/debug/paw' ;;
  package) run sh -c '/src/paw/scripts/linux/package.sh /target/linux-dist && mkdir -p /src/paw/src-tauri/target/linux-dist && cp /target/linux-dist/* /src/paw/src-tauri/target/linux-dist/' ;;
  shell) run bash ;;
  *) echo "build.sh test | package | shell" >&2; exit 2 ;;
esac
