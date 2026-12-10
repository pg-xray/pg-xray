#!/usr/bin/env bash
# Runs inside a build image (server/packaging/images): builds the server and the extension from this
# source tree and writes rpm or deb packages to the directory given. Started by
# server/build.sh package; reads the image description in /etc/xray-build.info.
#   XRAY_EDITION         plain (default): the pg-xray server and the extension packages
#                        pro: the pg-xray-pro server only (needs pro-server/ in the source)
#   XRAY_LICENSE_PUBKEY  pro: licence public key (64 hex)   XRAY_DEV_KEY=1  development key instead
#   XRAY_PG_SELECT       PostgreSQL majors to build (default: all in the image)
set -euo pipefail
OUTDIR="$1"
SRC="$(cd "$(dirname "$0")/../../.." && pwd)"
. /etc/xray-build.env
. /etc/xray-build.info
export CARGO_NET_OFFLINE=true
[ -n "${CARGO_BUILD_JOBS:-}" ] || unset CARGO_BUILD_JOBS
ARCH_RPM="$(uname -m)"
ARCH_DEB="$(command -v dpkg >/dev/null && dpkg --print-architecture || true)"
ver() { sed -n 's/^version = "\(.*\)"/\1/p' "$1" | head -1; }
SV="$(ver "$SRC/server/Cargo.toml")"
EV="$(ver "$SRC/extension/Cargo.toml")"
COMMIT="$(cat "$SRC/SOURCE_COMMIT" 2>/dev/null || echo unknown)"
WORK=/build/work
rm -rf "$WORK"; mkdir -p "$WORK"

# The two server packages replace each other (dnf swap / apt install): the same service, settings
# and data, a different binary. PKG is this one, OTHER the one it replaces.
EDITION="${XRAY_EDITION:-plain}"
case "$EDITION" in
    plain) PKG=pg-xray BINNAME=pg-xray OTHER=pg-xray-pro OTHERBIN=pg-xray-pro ;;
    pro) PKG=pg-xray-pro BINNAME=pg-xray-pro OTHER=pg-xray OTHERBIN=pg-xray ;;
    *) echo "XRAY_EDITION must be plain or pro" >&2; exit 1 ;;
esac
unset XRAY_ALLOW_DEV_LICENSE_KEY
if [ "$EDITION" = pro ]; then
    [ -d "$SRC/pro-server" ] || { echo "this source has no pro-server/" >&2; exit 1; }
    if [ "${XRAY_DEV_KEY:-0}" = 1 ]; then
        export XRAY_ALLOW_DEV_LICENSE_KEY=1
        unset XRAY_LICENSE_PUBKEY
        # Marked in the version, and sorts below the real release of the same number.
        SV="$SV~dev"
    else
        [ -n "${XRAY_LICENSE_PUBKEY:-}" ] || { echo "XRAY_LICENSE_PUBKEY is not set" >&2; exit 1; }
    fi
    PGS=""  # the extension packages come with the plain build; they serve both
else
    unset XRAY_LICENSE_PUBKEY
    PGS="${XRAY_PG_SELECT:-$XRAY_PG_MAJORS}"
fi
for v in $PGS; do
    case " $XRAY_PG_MAJORS " in *" $v "*) ;; *) echo "PostgreSQL $v is not in this image ($XRAY_PG_MAJORS): rebuild it with --pg" >&2; exit 1 ;; esac
done
echo "== $XRAY_OS $ARCH_RPM: $PKG $SV${PGS:+, extension $EV for PostgreSQL $PGS} (source $COMMIT)"

# ---- build -------------------------------------------------------------------------------
if [ "$EDITION" = pro ]; then
    (cd "$SRC/pro-server" && cargo build --release --locked -p xray-server-pro)
    BIN="$SRC/pro-server/target/release/pg-xray-pro"
    README="$SRC/pro-server/README.md"
    LICDOCS="$SRC/pro-server/EULA.md"; COPYRIGHT="$SRC/pro-server/EULA.md"; LICTAG=Proprietary
else
    (cd "$SRC/server" && cargo build --release --locked -p xray-server)
    BIN="$SRC/server/target/release/pg-xray"
    README="$SRC/server/README.md"
    LICDOCS="$SRC/server/LICENSE $SRC/server/NOTICE"; COPYRIGHT="$SRC/server/LICENSE"; LICTAG=Apache-2.0
fi
"$BIN" --version

pgc() { [ "$XRAY_PKG" = rpm ] && echo "/usr/pgsql-$1/bin/pg_config" || echo "/usr/lib/postgresql/$1/bin/pg_config"; }
for v in $PGS; do
    rm -rf "$WORK/ext$v"
    (cd "$SRC/extension/crates/pg_xray" &&
        cargo pgrx package --pg-config "$(pgc "$v")" --no-default-features --features "pg$v" --out-dir "$WORK/ext$v")
    find "$WORK/ext$v" -name '*.so' -exec strip --strip-unneeded {} +
done

# ---- staging trees -----------------------------------------------------------------------
stage_server() {
    local d="$WORK/server" doc="$1"
    rm -rf "$d"
    install -D -m 0755 "$BIN" "$d/usr/bin/$BINNAME"
    install -d "$d/usr/lib/systemd/system"
    sed "s#^ExecStart=/usr/bin/pg-xray\$#ExecStart=/usr/bin/$BINNAME#; s#/usr/share/doc/pg-xray/#/usr/share/doc/$PKG/#" \
        "$SRC/server/packaging/files/pg-xray.service" > "$d/usr/lib/systemd/system/pg-xray.service"
    chmod 0644 "$d/usr/lib/systemd/system/pg-xray.service"
    install -D -m 0640 "$SRC/server/packaging/files/pg-xray.env" "$d/etc/pg-xray/pg-xray.env"
    install -d "$d$doc"
    install -m 0644 "$README" $LICDOCS "$SRC/server/THIRD_PARTY_NOTICES.txt" "$d$doc/"
    install -d "$d$doc/docs"
    install -m 0644 "$SRC"/server/docs/*.md "$d$doc/docs/"
    if [ "$EDITION" = pro ]; then install -m 0644 "$SRC"/pro-server/docs/* "$d$doc/docs/"; fi
}
stage_ext() { # <pg major> <doc dir>
    local d="$WORK/extstage$1"
    rm -rf "$d"; cp -a "$WORK/ext$1" "$d"
    install -d "$d$2"
    install -m 0644 "$SRC/extension/LICENSE" "$SRC/extension/NOTICE" "$SRC/extension/README.md" "$d$2/"
}

DESC_SERVER="PG X-Ray server: reads the pg_xray extension, judges where PostgreSQL spends its DB time and serves the web screen."
[ "$EDITION" = pro ] && DESC_SERVER="$DESC_SERVER Pro: stored history, period analysis, plans, reports and export, activated by a licence. Replaces $OTHER (same service, settings and data)."
SUMMARY="PG X-Ray PostgreSQL bottleneck monitor (server)"
[ "$EDITION" = pro ] && SUMMARY="PG X-Ray Pro PostgreSQL bottleneck monitor (server)"
DESC_EXT="pg_xray: PG X-Ray collector extension (session waits, per-process CPU and engine statistics in shared memory)."

# ---- rpm ---------------------------------------------------------------------------------
rpm_build() { # <spec> <stage dir>
    local top="$WORK/rpmbuild"
    rm -rf "$top"; mkdir -p "$top"/{BUILD,RPMS,SPECS,SRPMS,SOURCES}
    rpmbuild -bb --quiet --define "_topdir $top" --define "stage $2" --define "dist .$XRAY_OS" "$1"
    find "$top/RPMS" -name '*.rpm' -exec cp {} "$OUTDIR/" \;
}
files_of() { (cd "$1" && find . -type f -o -type l | sed 's#^\.##' | sort); }

if [ "$XRAY_PKG" = rpm ]; then
    stage_server /usr/share/doc/$PKG
    RV="${SV%%~*}"; RREL=1; [ "$SV" != "$RV" ] && RREL="0.dev"
    cat > "$WORK/server.spec" <<SPEC
%global debug_package %{nil}
%global _build_id_links none
%global __brp_strip %{nil}
Name: $PKG
Version: $RV
Release: $RREL%{?dist}
Summary: $SUMMARY
License: $LICTAG
Requires(pre): shadow-utils
Conflicts: $OTHER
%description
$DESC_SERVER
Source commit $COMMIT.
%install
cp -a %{stage}/. %{buildroot}/
%pre
getent group pg-xray >/dev/null || groupadd -r pg-xray
getent passwd pg-xray >/dev/null || useradd -r -g pg-xray -d /var/lib/pg-xray -s /sbin/nologin -c "PG X-Ray" pg-xray
exit 0
%post
systemctl daemon-reload >/dev/null 2>&1 || :
%preun
# Removed for good, not swapped for $OTHER (whose binary is then already in place): stop the service.
if [ \$1 -eq 0 ] && [ ! -e /usr/bin/$OTHERBIN ]; then systemctl --no-reload disable --now pg-xray.service >/dev/null 2>&1 || :; fi
%postun
systemctl daemon-reload >/dev/null 2>&1 || :
%posttrans
# After an upgrade or a swap from $OTHER: run the new binary.
systemctl daemon-reload >/dev/null 2>&1 || :
systemctl try-restart pg-xray.service >/dev/null 2>&1 || :
%files
%attr(0755,root,root) /usr/bin/$BINNAME
%attr(0644,root,root) /usr/lib/systemd/system/pg-xray.service
%dir %attr(0750,root,pg-xray) /etc/pg-xray
%config(noreplace) %attr(0640,root,pg-xray) /etc/pg-xray/pg-xray.env
%dir %attr(0700,pg-xray,pg-xray) /var/lib/pg-xray
%doc /usr/share/doc/$PKG
SPEC
    mkdir -p "$WORK/server/var/lib/pg-xray"
    rpm_build "$WORK/server.spec" "$WORK/server"

    for v in $PGS; do
        stage_ext "$v" "/usr/share/doc/pg_xray_$v"
        d="$WORK/extstage$v"
        {
            cat <<SPEC
%global debug_package %{nil}
%global _build_id_links none
%global __brp_strip %{nil}
Name: pg_xray_$v
Version: $EV
Release: 1%{?dist}
Summary: pg_xray collector extension for PostgreSQL $v
License: Apache-2.0
Requires: postgresql$v-server
%description
$DESC_EXT
Add pg_xray to shared_preload_libraries, restart PostgreSQL, then CREATE EXTENSION pg_xray.
%install
cp -a %{stage}/. %{buildroot}/
%files
SPEC
            files_of "$d" | grep -v "^/usr/share/doc/" | sed 's/^/%attr(0644,root,root) /; s#^%attr(0644,root,root) \(.*\.so\)$#%attr(0755,root,root) \1#'
            echo "%doc /usr/share/doc/pg_xray_$v"
        } > "$WORK/ext$v.spec"
        rpm_build "$WORK/ext$v.spec" "$d"
    done
fi

# ---- deb ---------------------------------------------------------------------------------
deb_depends() { # <dir with ELF files> -> shlibs dependency list
    local t="$WORK/shlibs" files
    rm -rf "$t"; mkdir -p "$t/debian"
    printf 'Source: x\n\nPackage: x\nArchitecture: any\n' > "$t/debian/control"
    files="$(find "$1" -type f \( -name '*.so' -o -perm -u+x \) -exec sh -c 'head -c4 "$1" | grep -q ELF' _ {} \; -print)"
    (cd "$t" && dpkg-shlibdeps -O --ignore-missing-info $files 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
}
deb_build() { # <stage> <file name>
    find "$1" -type d -exec chmod 0755 {} +
    dpkg-deb --root-owner-group -Zxz --build "$1" "$OUTDIR/$2" >/dev/null
}

if [ "$XRAY_PKG" = deb ]; then
    DV="$SV-1~$XRAY_OS"
    stage_server /usr/share/doc/$PKG
    d="$WORK/server"
    cp "$COPYRIGHT" "$d/usr/share/doc/$PKG/copyright"
    mkdir -p "$d/DEBIAN"
    cat > "$d/DEBIAN/control" <<CTL
Package: $PKG
Version: $DV
Architecture: $ARCH_DEB
Maintainer: PG X-Ray Community <support@invalid>
Section: database
Priority: optional
Depends: adduser, $(deb_depends "$d/usr/bin")
Conflicts: $OTHER
Replaces: $OTHER
Description: $SUMMARY
 $DESC_SERVER
 Source commit $COMMIT.
CTL
    echo /etc/pg-xray/pg-xray.env > "$d/DEBIAN/conffiles"
    cat > "$d/DEBIAN/postinst" <<'SH'
#!/bin/sh
set -e
if [ "$1" = configure ]; then
    getent passwd pg-xray >/dev/null ||
        adduser --system --group --home /var/lib/pg-xray --no-create-home --shell /usr/sbin/nologin pg-xray >/dev/null
    install -d -o pg-xray -g pg-xray -m 0700 /var/lib/pg-xray
    chown root:pg-xray /etc/pg-xray /etc/pg-xray/pg-xray.env
    chmod 0750 /etc/pg-xray
    chmod 0640 /etc/pg-xray/pg-xray.env
    if [ -d /run/systemd/system ]; then
        systemctl daemon-reload || true
        # an upgrade, or a swap from the other server package: run the new binary
        systemctl try-restart pg-xray.service || true
    fi
fi
exit 0
SH
    cat > "$d/DEBIAN/prerm" <<'SH'
#!/bin/sh
set -e
# "remove in-favour <package>": replaced by the other server package, which keeps the service.
if [ "$1" = remove ] && [ "$2" != in-favour ] && [ -d /run/systemd/system ]; then
    systemctl disable --now pg-xray.service >/dev/null 2>&1 || true
fi
exit 0
SH
    cat > "$d/DEBIAN/postrm" <<'SH'
#!/bin/sh
set -e
if [ -d /run/systemd/system ]; then systemctl daemon-reload >/dev/null 2>&1 || true; fi
# The data in /var/lib/pg-xray and the pg-xray account are kept, also on purge.
exit 0
SH
    chmod 0755 "$d/DEBIAN/postinst" "$d/DEBIAN/prerm" "$d/DEBIAN/postrm"
    deb_build "$d" "${PKG}_${DV}_${ARCH_DEB}.deb"
    chmod 0640 "$d/etc/pg-xray/pg-xray.env"

    for v in $PGS; do
        pkg="postgresql-$v-pg-xray"
        stage_ext "$v" "/usr/share/doc/$pkg"
        d="$WORK/extstage$v"
        cp "$SRC/extension/LICENSE" "$d/usr/share/doc/$pkg/copyright"
        mkdir -p "$d/DEBIAN"
        cat > "$d/DEBIAN/control" <<CTL
Package: $pkg
Version: $EV-1~$XRAY_OS
Architecture: $ARCH_DEB
Maintainer: PG X-Ray Community <support@invalid>
Section: database
Priority: optional
Depends: postgresql-$v, $(deb_depends "$d")
Description: pg_xray collector extension for PostgreSQL $v
 $DESC_EXT
 Add pg_xray to shared_preload_libraries, restart PostgreSQL, then CREATE EXTENSION pg_xray.
CTL
        deb_build "$d" "${pkg}_$EV-1~${XRAY_OS}_${ARCH_DEB}.deb"
    done
fi

# ---- done --------------------------------------------------------------------------------
(cd "$OUTDIR" && rm -f SHA256SUMS && sha256sum -- *.rpm *.deb 2>/dev/null > SHA256SUMS || true)
chown -R "${HOST_UID:-0}:${HOST_GID:-0}" "$OUTDIR" 2>/dev/null || true
ls -l "$OUTDIR"
