# The harness "basic": what a node's sandbox has when its factory names no other,
# and what a harness's own packages are added to.
FROM alpine:3.22
RUN apk add --no-cache bash ca-certificates coreutils curl findutils git grep jq python3 ripgrep sed tar
ENV HOME=/root
WORKDIR /work
