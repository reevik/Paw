# A node's sandbox: Paw Agent and the usual tools. For a node that needs more
# (a compiler, a test runner), build an image FROM this one and name it in the
# Factory (spec.sandbox.image, or spec.nodes.<id>.image).
FROM alpine:3.22
RUN apk add --no-cache bash ca-certificates coreutils curl findutils git grep jq python3 ripgrep sed tar
# The sandbox is the whole machine here, so Paw's own (bubblewrap) is off.
RUN mkdir -p /paw /work && printf '{"sandbox":{"enabled":false}}' > /paw/settings.json
COPY out/paw-node /usr/local/bin/paw-node
ENV PAW_CONFIG_DIR=/paw HOME=/root PORT=80
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/paw-node"]
