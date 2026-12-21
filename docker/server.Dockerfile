# syntax=docker/dockerfile:1
# PG X-Ray monitoring server, made from the released Debian 12 package: the same binary that
# `apt install` puts in place, checked against the release's SHA256SUMS.
# Build from the repository root:
#   docker build -f docker/server.Dockerfile --build-arg VERSION=0.1.0 -t pg-xray .
# BASE_URL points at a mirror of the release files instead of GitHub.
ARG DEBIAN=bookworm-slim

FROM debian:${DEBIAN} AS fetch
ARG VERSION
ARG REVISION=1
ARG TARGETARCH
ARG BASE_URL=https://github.com/pg-xray/pg-xray/releases/download/v${VERSION}
ADD ${BASE_URL}/SHA256SUMS /pkg/
ADD ${BASE_URL}/pg-xray_${VERSION}-${REVISION}.debian12_${TARGETARCH}.deb /pkg/
# SHA256SUMS of 0.1.0 names the deb files with "~" where the download has "."
RUN set -eu; cd /pkg; deb="pg-xray_${VERSION}-${REVISION}.debian12_${TARGETARCH}.deb"; \
    sed 's/~/./' SHA256SUMS | grep "  ${deb}\$" > want; test -s want; sha256sum -c want; \
    dpkg-deb -x "$deb" /out

FROM debian:${DEBIAN}
ARG VERSION
COPY --from=fetch /out/usr/bin/pg-xray /usr/bin/pg-xray
COPY --from=fetch /out/usr/share/doc/pg-xray/ /usr/share/doc/pg-xray/
RUN set -eu; groupadd --system --gid 999 pg-xray; \
    useradd --system --uid 999 --gid pg-xray --home-dir /var/lib/pg-xray --shell /usr/sbin/nologin pg-xray; \
    install -d -o pg-xray -g pg-xray -m 0700 /var/lib/pg-xray
# Inside the container it listens on every address; publish the port on 127.0.0.1 (as the demo
# does) or set XRAY_TLS_CERT and XRAY_TLS_KEY before others can reach it.
ENV XRAY_LISTEN=0.0.0.0:8080 \
    XRAY_DATA_DIR=/var/lib/pg-xray \
    RUST_LOG=info
USER pg-xray
WORKDIR /var/lib/pg-xray
VOLUME /var/lib/pg-xray
EXPOSE 8080
LABEL org.opencontainers.image.title="PG X-Ray" \
      org.opencontainers.image.description="PostgreSQL bottleneck monitor: lock chains and the blocking session, wait events, session history and replay" \
      org.opencontainers.image.source="https://github.com/pg-xray/pg-xray" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}"
ENTRYPOINT ["/usr/bin/pg-xray"]
