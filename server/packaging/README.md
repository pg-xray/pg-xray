# Building packages

Builds the server package (`pg-xray`) and the extension packages (`pg_xray`, one per PostgreSQL major) as rpm and deb, inside Docker.

The host needs only Docker (with buildx) and git. Rust, the PostgreSQL headers and rpmbuild/dpkg are all inside the images.

## Layout

```
pg-xray/
  extension/            extension source
  server/
    build.sh            entry point of package builds
    packaging/
      os.list           supported OSes (OS id, Dockerfile, build arguments, rpm/deb)
      images/           build image definitions (el.Dockerfile, deb.Dockerfile, common.sh)
      inside/package.sh builds and packages inside the container
      files/            the systemd service and settings file that go into the package
      test/             install tests on a clean machine: the packages (install-test.sh) and
                        the curl | sh installer install.sh (install-script-test.sh), with their Dockerfile
      README.md         this document
    crates/ web/ lang/  server source
```

`server/build.sh` builds the extension packages too, from the `extension/` source beside it.

Build images do not depend on the version. Once made, each version only brings in its **source bundle** to build packages from.
The source bundle holds every dependency crate (`cargo vendor`), so building packages needs no network.

## 1. Build images (once)

```bash
bash server/build.sh images
```

Makes 14 images: 7 OSes (el8, el9, el10, debian12, debian13, ubuntu22.04, ubuntu24.04) by 2 architectures (amd64, arm64). Images are named `pg-xray-build:<OS>-<arch>`.
The architecture is chosen with `docker build --platform linux/<arch>`; an architecture other than the host's runs emulated and is much slower.

```bash
bash server/build.sh images --os el9,ubuntu24.04 --arch amd64     # a subset
```

```bash
bash server/build.sh images --pg 15,16,17,18,19                   # PostgreSQL majors to include (default 16,18)
```

The release workflow (`.github/workflows/release.yml`) includes every supported major, 15 to 19. A major that the PostgreSQL repository has no build of for an OS (PostgreSQL 19 on EL 8, for example) is left out of that image with a note in the build log, so that OS gets no extension package for it, and the install test notes it as not tested.

To carry images to another machine (an offline network, say):

```bash
bash server/build.sh save-images /media/usb/images
```

```bash
bash server/build.sh load-images /media/usb/images
```

`server/build.sh list` shows which images there are.

## 2. Source bundle (per version)

```bash
bash server/build.sh bundle --out dist
```

Makes `dist/src/pg-xray-<version>-src.tar.gz` from the current commit (HEAD). Uncommitted changes are not in it.
`pro-server/` is left out (`--pro` puts it in, named `pg-xray-pro-<version>-src.tar.gz`). This step downloads crates, so it needs the network.

## 3. Packages

```bash
bash server/build.sh package --out dist --src dist/src/pg-xray-0.1.0-src.tar.gz
```

- Without `--src` it first makes a source bundle from HEAD.
- `--jobs N` compiles less at once. DuckDB needs about 1 GB of memory per job, so with little Docker memory (6 GB, say) use `--jobs 2`.
- `--os`, `--arch` and `--pg` build a subset. `--pg` picks among the majors in the image.

Results land in `<out>/<arch>/<OS>/`, with a `SHA256SUMS` in each folder.

```
dist/
  amd64/el9/        pg-xray-0.1.0-1.el9.x86_64.rpm
                    pg_xray_16-0.1.0-1.el9.x86_64.rpm  pg_xray_18-0.1.0-1.el9.x86_64.rpm
  arm64/ubuntu24.04/ pg-xray_0.1.0-1~ubuntu24.04_arm64.deb
                    postgresql-16-pg-xray_0.1.0-1~ubuntu24.04_arm64.deb  postgresql-18-pg-xray_…
```

No host folder is shared with the containers: the source bundle goes in on standard input, and results come out with `docker cp`.

## Package contents

| Package | Installs |
|---|---|
| `pg-xray` (rpm), `pg-xray` (deb) | `/usr/bin/pg-xray`, `/usr/lib/systemd/system/pg-xray.service`, `/etc/pg-xray/pg-xray.env` (settings, not overwritten on upgrade), `/var/lib/pg-xray` (0700), the system account `pg-xray`, docs in `/usr/share/doc/pg-xray` |
| `pg_xray_<N>` (rpm, PGDG paths `/usr/pgsql-<N>`) | `pg_xray.so`, `pg_xray.control`, `pg_xray--<version>.sql`. Depends on `postgresql<N>-server` |
| `postgresql-<N>-pg-xray` (deb, `/usr/lib/postgresql/<N>`, `/usr/share/postgresql/<N>`) | The same files. Depends on `postgresql-<N>` |

On upgrade the server restarts only if it was running (`try-restart`). Removing stops and disables the service but keeps the data in `/var/lib/pg-xray` and the `pg-xray` account. On rpm, a `pg-xray.env` you changed is kept as `pg-xray.env.rpmsave`.

## Pro package

`--pro` works only with the `pro-server/` source (not public) beside it. The `pg-xray-pro` package shares the service (`pg-xray.service`), settings (`/etc/pg-xray`) and data (`/var/lib/pg-xray`) with `pg-xray`, and the two conflict (Conflicts).
Swapping with `dnf swap pg-xray pg-xray-pro` or `apt install ./pg-xray-pro_….deb` keeps the settings and whether the service is enabled, and a running service restarts on the new binary.
(The package leaving does not stop the service when the other binary is present or, on deb, for `remove in-favour`; the package arriving restarts it in rpm `%posttrans` / deb `postinst`.)

## Release builds

Push the tag in one of two ways. In GitHub, **Actions › tag › Run workflow** with a version (such as `0.1.0`) tags the newest commit of main as `v<version>` and runs the build below (from a phone browser too). From a computer: `git tag -a v0.1.0 -m "PG X-Ray 0.1.0" && git push origin v0.1.0`.

If a tag's build failed or needed a fix before it was published, run **Actions › tag** again with the same version and **Replace** ticked: it deletes the draft release of that tag, re-makes the tag on the newest commit of main and builds again. It stops if a published release has that tag; release a new version then.

With a `v<version>` tag (equal to the version in the server's `Cargo.toml`), GitHub Actions builds the 7 OSes by 2 architectures with this script (arm64 natively on arm64 runners), installs each package set on a clean machine of its OS and checks that it works (`test/install-test.sh`), and attaches the packages and `SHA256SUMS` to a **draft** release of that tag once every install test passed. A maintainer reviews the draft and presses Publish to make it public.
Run workflow on the release workflow builds only the OSes and architectures chosen and keeps them as workflow artifacts. Pull requests that change packaging build el9 and ubuntu24.04 on amd64, with their install tests.

Publishing a release runs the **install-script** workflow: on a clean machine of every OS and architecture, `install.sh` (at the top of the repository, the installer the README leads with) installs that release's extension for PostgreSQL from PGDG and the server, and checks they work. Pull requests that change `install.sh` run it against the newest release.

- Release builds use link-time optimisation (LTO) and strip symbols. The extension `.so` is stripped too.
