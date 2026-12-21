# syntax=docker/dockerfile:1
# The official postgres image with the pg_xray extension from the released Debian 12 package,
# preloaded and created at first start. For trying PG X-Ray, not for production databases.
# Build from the repository root:
#   docker build -f docker/postgres.Dockerfile --build-arg VERSION=0.1.0 --build-arg PG_MAJOR=18 -t pg-xray-postgres:18 .
# BASE_URL points at a mirror of the release files instead of GitHub.
ARG PG_MAJOR=18

FROM postgres:${PG_MAJOR}-bookworm AS fetch
ARG PG_MAJOR
ARG VERSION
ARG REVISION=1
ARG TARGETARCH
ARG BASE_URL=https://github.com/pg-xray/pg-xray/releases/download/v${VERSION}
ADD ${BASE_URL}/SHA256SUMS /pkg/
ADD ${BASE_URL}/postgresql-${PG_MAJOR}-pg-xray_${VERSION}-${REVISION}.debian12_${TARGETARCH}.deb /pkg/
# SHA256SUMS of 0.1.0 names the deb files with "~" where the download has "."
RUN set -eu; cd /pkg; deb="postgresql-${PG_MAJOR}-pg-xray_${VERSION}-${REVISION}.debian12_${TARGETARCH}.deb"; \
    sed 's/~/./' SHA256SUMS | grep "  ${deb}\$" > want; test -s want; sha256sum -c want; \
    mv "$deb" /pkg/pg-xray.deb

FROM postgres:${PG_MAJOR}-bookworm
ARG VERSION
RUN --mount=type=bind,from=fetch,source=/pkg,target=/pkg \
    set -eu; dpkg -i /pkg/pg-xray.deb; \
    printf "\nshared_preload_libraries = 'pg_xray'\n" >> /usr/share/postgresql/postgresql.conf.sample
COPY docker/initdb/ /docker-entrypoint-initdb.d/
COPY extension/scripts/load.sh /usr/local/bin/pg-xray-load
RUN chmod 0755 /usr/local/bin/pg-xray-load
LABEL org.opencontainers.image.title="PostgreSQL with pg_xray" \
      org.opencontainers.image.description="The official postgres image with the PG X-Ray collector extension preloaded, for trying PG X-Ray" \
      org.opencontainers.image.source="https://github.com/pg-xray/pg-xray" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}"
