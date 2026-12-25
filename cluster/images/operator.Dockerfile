FROM alpine:3.22
RUN apk add --no-cache ca-certificates git tar && adduser -D -u 1000 paw && mkdir -p /work /data && chown paw /work /data
COPY out/kubectl-ate /usr/local/bin/kubectl-ate
COPY out/paw-operator /usr/local/bin/paw-operator
ENV PAW_CONFIG_DIR=/data/home HOME=/data
USER 1000:1000
WORKDIR /data
ENTRYPOINT ["/usr/local/bin/paw-operator"]
