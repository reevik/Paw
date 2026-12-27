# Paw's own part of a sandbox: one static program. Substrate mounts this image
# beside the harness's (at /opt/paw), so a harness can be any image.
FROM scratch
COPY out/paw-node /paw-node
