# For PGXN clients (`pgxn install pg_xray`) and `make && sudo make install` from a source checkout.
# The extension is built with cargo-pgrx by scripts/build.sh, not with PGXS: it needs Rust
# (https://rustup.rs), clang, the server headers of the PostgreSQL that PG_CONFIG names (Debian/Ubuntu:
# postgresql-server-dev-N, RHEL: postgresqlN-devel) and the network the first time (crates, cargo-pgrx).
# Run `make` as a normal user and `make install` as root. Servers are better installed from the
# rpm/deb packages on the releases page.
PG_CONFIG ?= pg_config
PG_CONFIG_PATH := $(shell command -v $(PG_CONFIG))
PGV := $(shell $(PG_CONFIG) --version | grep -oE '[0-9]+' | head -1)
OUT := out/pg$(PGV)
LIBDIR = $(DESTDIR)$(shell $(PG_CONFIG) --pkglibdir)
EXTDIR = $(DESTDIR)$(shell $(PG_CONFIG) --sharedir)/extension

all:
	bash scripts/build.sh "$(PG_CONFIG_PATH)"

install:
	@test -f $(OUT)/pg_xray.so || { echo "run make first (as a normal user)"; exit 1; }
	install -d "$(LIBDIR)" "$(EXTDIR)"
	install -m 755 $(OUT)/pg_xray.so "$(LIBDIR)/"
	install -m 644 $(OUT)/pg_xray.control $(OUT)/pg_xray--*.sql "$(EXTDIR)/"

installcheck:
	@echo "pg_xray needs shared_preload_libraries and a restart; scripts/verify.sh has its checks"

.PHONY: all install installcheck
