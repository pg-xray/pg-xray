#!/bin/sh
# Runs once, when the postgres image creates its database: creates the extension in the database
# the collector connects to (xray.database, 'postgres' by default) and, when XRAY_MON_PASSWORD is
# set, the monitoring role the PG X-Ray server signs in as.
set -eu
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres -c 'CREATE EXTENSION IF NOT EXISTS pg_xray'
if [ -n "${XRAY_MON_PASSWORD:-}" ]; then
    psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres -v pw="$XRAY_MON_PASSWORD" <<'SQL'
CREATE ROLE xray_mon LOGIN PASSWORD :'pw';
GRANT pg_monitor TO xray_mon;
SQL
fi
