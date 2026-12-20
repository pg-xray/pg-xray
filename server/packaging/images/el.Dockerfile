# Build environment for Rocky/RHEL-compatible packages (EL 8, 9, 10). It holds no PG X-Ray
# source: every version is brought in as a source bundle when packaging.
#   docker build --platform linux/amd64 --build-arg EL=9 -f el.Dockerfile -t pg-xray-build:el9-amd64 .
ARG EL=9
FROM rockylinux/rockylinux:${EL}
ARG EL
ARG PG_MAJORS="16 18"
ARG RUST_VERSION=1.100.1
ARG PGRX_VERSION=0.19.5
RUN set -eux; \
    dnf -y install dnf-plugins-core; \
    if [ "$EL" = 8 ]; then dnf config-manager --set-enabled powertools; dnf -qy module disable postgresql; \
    else dnf config-manager --set-enabled crb; fi; \
    dnf -y install epel-release; \
    dnf -y install "https://download.postgresql.org/pub/repos/yum/reporpms/EL-${EL}-$(uname -m)/pgdg-redhat-repo-latest.noarch.rpm"; \
    dnf -y install gcc gcc-c++ make pkgconf clang clang-devel rpm-build git tar gzip xz findutils which binutils openssl-devel; \
    if [ "$EL" = 8 ]; then dnf -y install gcc-toolset-13-gcc-c++; \
        echo 'export PATH=/opt/rh/gcc-toolset-13/root/usr/bin:$PATH' > /etc/xray-build.env; \
    else : > /etc/xray-build.env; fi; \
    have=""; \
    for v in $PG_MAJORS; do \
        if dnf -q list --available "postgresql${v}-server" >/dev/null 2>&1; then \
            dnf -y install "postgresql${v}-devel" "postgresql${v}-server"; have="$have $v"; \
        else echo "note: PGDG has no PostgreSQL $v for EL $EL ($(uname -m)); its extension package is left out"; fi; \
    done; \
    [ -n "$have" ] || { echo "none of PostgreSQL $PG_MAJORS is available for EL $EL" >&2; exit 1; }; \
    echo $have > /etc/xray-pg-majors; \
    dnf clean all
COPY common.sh /usr/local/lib/xray-build/common.sh
# Only the majors PGDG ships for this EL release (PostgreSQL 19 has no EL 8 build, for example).
RUN bash /usr/local/lib/xray-build/common.sh "el${EL}" rpm "$RUST_VERSION" "$PGRX_VERSION" $(cat /etc/xray-pg-majors)
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PGRX_HOME=/opt/pgrx PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
WORKDIR /build
