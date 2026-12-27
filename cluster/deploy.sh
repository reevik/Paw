#!/bin/sh
# Build the images, put them in the cluster's local registry and install the
# operator. Run it again after a change.
set -eu
cd "$(dirname "$0")"
home="${PAW_CLUSTER_HOME:-$HOME/.paw-cluster}"
context="${PAW_CLUSTER_CONTEXT:-paw}"
registry="localhost:5001"
version="$(cat SUBSTRATE_VERSION)"
bin="$home/tools/bin"
k() { "$bin/kubectl" --context "$context" "$@"; }
ate() { "$bin/kubectl-ate" --context "$context" "$@"; }

./build.sh
arch="$(uname -m | sed 's/aarch64/arm64/; s/x86_64/amd64/')"
tool="$home/tools/linux/kubectl-ate-linux-$arch-$version"
if [ ! -f "$tool" ]; then
  mkdir -p "$home/tools/linux"
  from="https://github.com/agent-substrate/substrate/releases/download/$version/kubectl-ate-linux-$arch"
  curl -fsSL "$from" -o "$tool.new"
  want="$(curl -fsSL "$from.sha256" | cut -d' ' -f1)"
  got="$(shasum -a 256 "$tool.new" | cut -d' ' -f1)"
  [ "$want" = "$got" ] || { echo "kubectl-ate: the checksum doesn't match" >&2; exit 1; }
  mv "$tool.new" "$tool"
fi
cp "$tool" out/kubectl-ate
chmod 755 out/kubectl-ate

# The image with its digest: Substrate takes no tags.
push() {
  docker build --quiet --file "images/$1.Dockerfile" --tag "$registry/paw-$1" . >&2 &&
  docker push --quiet "$registry/paw-$1" >&2 &&
  docker inspect --format '{{index .RepoDigests 0}}' "$registry/paw-$1"
}
BASIC_IMAGE="$(push basic)"
PAW_IMAGE="$(push sandbox)"
OPERATOR_IMAGE="$(push operator)"
WORKER_IMAGE="ghcr.io/agent-substrate/substrate/ateworker-gvisor:$version"

ate get atespace paw >/dev/null 2>&1 || ate create atespace paw
ate get access-policy -a paw -o yaml 2>/dev/null | grep -q paw-operator || ate create access-policy -a paw -f manifests/access.yaml
k -n ate-system patch configmap k8s-credential-provider-namespace-policy --patch-file manifests/keys-policy.yaml
k apply -f manifests/crd.yaml
sed -e "s|\${BASIC_IMAGE}|$BASIC_IMAGE|" -e "s|\${PAW_IMAGE}|$PAW_IMAGE|" -e "s|\${OPERATOR_IMAGE}|$OPERATOR_IMAGE|" -e "s|\${WORKER_IMAGE}|$WORKER_IMAGE|" manifests/operator.yaml | k apply -f -
k -n paw-system rollout restart deployment/paw-operator
k -n paw-system rollout status deployment/paw-operator --timeout 3m
