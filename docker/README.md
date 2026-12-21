# Docker images and the demo

Images made from the released Debian 12 packages, checked against the release's `SHA256SUMS`. They hold the same binaries as `apt install`.

| Image | What |
|---|---|
| `ghcr.io/pg-xray/pg-xray:<version>` | The monitoring server ([`server.Dockerfile`](server.Dockerfile)) |
| `ghcr.io/pg-xray/pg-xray-postgres:<pg>-<version>` | The official `postgres:<pg>-bookworm` image with `pg_xray` preloaded and created at first start, PostgreSQL 15 to 19 ([`postgres.Dockerfile`](postgres.Dockerfile)). For trying PG X-Ray, not for production databases |

Both are built for amd64 and arm64 and pushed by [`.github/workflows/docker.yml`](../.github/workflows/docker.yml) when a release is published. Where an image is not in the registry yet, `docker compose` builds it from these files.

## The demo

```bash
docker compose -f docker/compose.yaml up -d --wait
docker compose -f docker/compose.yaml logs pg-xray | grep "setup code"
```

Open http://localhost:8080 and create the first admin with the setup code. Then run a test load and watch the screen ([scenarios](../README.md#putting-test-load-on-and-watching-it)):

```bash
docker compose -f docker/compose.yaml exec db pg-xray-load lock
```

| Variable | Default | What |
|---|---|---|
| `PG_XRAY_VERSION` | `0.1.0` | Release to run |
| `PG_MAJOR` | `18` | PostgreSQL major, 15 to 19 |
| `PG_XRAY_PORT` | `8080` | Port on 127.0.0.1 for the web UI |

`docker compose -f docker/compose.yaml down -v` removes it with its data. The passwords in `compose.yaml` are for the demo on your own machine only.

[`smoke-test.sh`](smoke-test.sh) runs the demo end to end (setup, lock scenario, lock verdict naming `load-blocker`), as CI does.

## The server image on its own

Point it at your PostgreSQL with `PG_DSN` (a role with `pg_monitor`; the [installation guide](../server/docs/install.md) has the setup). Every setting in `/etc/pg-xray/pg-xray.env` of the package is an environment variable here. Keep `/var/lib/pg-xray` on a volume: it holds the accounts, the UI settings and the audit log.

```bash
docker run -d --name pg-xray -p 127.0.0.1:8080:8080 -v pg-xray-data:/var/lib/pg-xray \
  -e PG_DSN="host=db.example.com user=xray_mon password=... dbname=postgres sslmode=require" \
  ghcr.io/pg-xray/pg-xray:0.1.0
```

Inside the container it listens on every address. Publish the port on 127.0.0.1 as above, or give it a certificate (`XRAY_TLS_CERT`, `XRAY_TLS_KEY`) before others can reach it.

## Building them yourself

From the repository root:

```bash
docker build -f docker/server.Dockerfile --build-arg VERSION=0.1.0 -t pg-xray .
```

```bash
docker build -f docker/postgres.Dockerfile --build-arg VERSION=0.1.0 --build-arg PG_MAJOR=18 -t pg-xray-postgres:18 .
```

`--build-arg BASE_URL=...` downloads the release files from a mirror instead of GitHub.
