# Build environment for Debian/Ubuntu packages. It holds no PG X-Ray source: every version is
# brought in as a source bundle when packaging.
# libicu-dev: the server headers include ICU (utils/pg_locale.h), and not every OS's
# postgresql-server-dev-N pulls it in (PostgreSQL 15 on Debian 13 does not).
#   docker build --platform linux/arm64 --build-arg BASE=debian:12 --build-arg OS=debian12 -f deb.Dockerfile -t pg-xray-build:debian12-arm64 .
ARG BASE=debian:12
FROM ${BASE}
ARG OS=debian12
ARG PG_MAJORS="16 18"
ARG RUST_VERSION=1.100.1
ARG PGRX_VERSION=0.19.5
ENV DEBIAN_FRONTEND=noninteractive
RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl gnupg build-essential pkg-config clang libclang-dev \
        git dpkg-dev binutils xz-utils libssl-dev libicu-dev postgresql-common; \
    /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y; \
    for v in $PG_MAJORS; do apt-get install -y --no-install-recommends "postgresql-server-dev-${v}"; done; \
    : > /etc/xray-build.env; \
    rm -rf /var/lib/apt/lists/*
COPY common.sh /usr/local/lib/xray-build/common.sh
RUN bash /usr/local/lib/xray-build/common.sh "$OS" deb "$RUST_VERSION" "$PGRX_VERSION" $PG_MAJORS
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PGRX_HOME=/opt/pgrx PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
WORKDIR /build
