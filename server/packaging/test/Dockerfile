# A clean machine with systemd, to install the release packages on as README.md says
# (server/packaging/test/install-test.sh). Only what such a machine has, plus the test's own tools
# (curl, python3, sudo). Run with --privileged --cgroupns=host so systemd can start.
# EL images ship without /etc/shadow and without a PAM profile (authselect); an installed system
# has both, and sudo needs them. Debian/Ubuntu images carry a policy-rc.d that stops packages from
# starting services; an installed system has none.
#   docker build --build-arg BASE=rockylinux/rockylinux:9 -t pg-xray-install:el9 server/packaging/test
ARG BASE=ubuntu:24.04
FROM ${BASE}
RUN set -eux; \
    if command -v dnf >/dev/null; then \
        dnf -y install systemd procps-ng python3 sudo findutils hostname which shadow-utils authselect && dnf clean all; \
        pwconv; \
        { authselect select local --force || authselect select minimal --force; }; \
        ln -sf /usr/lib/systemd/systemd /sbin/init; \
    else \
        export DEBIAN_FRONTEND=noninteractive; apt-get update; \
        apt-get install -y --no-install-recommends systemd systemd-sysv ca-certificates curl python3 sudo procps; \
        rm -rf /var/lib/apt/lists/* /usr/sbin/policy-rc.d; \
    fi; \
    command -v curl || { dnf -y install curl || dnf -y install curl-minimal; }
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
