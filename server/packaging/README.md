# 패키지 빌드

서버 패키지(`pg-xray`)와 확장 패키지(`pg_xray`, PostgreSQL 주 버전별)를 도커 안에서 rpm·deb로 만듭니다.

호스트에 필요한 것은 도커(buildx 포함)와 git뿐입니다. Rust, PostgreSQL 헤더, rpmbuild/dpkg는 모두 이미지 안에 있습니다.

## 구성

```
pg-xray/
  extension/            확장 소스
  server/
    build.sh            패키지 빌드 진입점
    packaging/
      os.list           지원 OS 목록 (OS 아이디, Dockerfile, 빌드 인자, rpm/deb)
      images/           빌드 환경 이미지 정의 (el.Dockerfile, deb.Dockerfile, common.sh)
      inside/package.sh 컨테이너 안에서 빌드하고 패키지를 만드는 스크립트
      files/            패키지에 들어가는 systemd 서비스와 설정 파일
      README.md         이 문서
    crates/ web/ lang/  서버 소스
```

`server/build.sh`는 서버 패키지와 함께, 옆의 `extension/` 소스로 확장 패키지도 만듭니다.

빌드 환경 이미지는 버전과 무관합니다. 한 번 만들어 두면 버전마다 **소스 묶음**만 반입해서 패키지를 만듭니다.
소스 묶음에는 모든 의존 크레이트가 들어 있어서(`cargo vendor`) 패키지를 만들 때는 네트워크가 필요 없습니다.

## 1. 빌드 환경 이미지 (한 번)

```bash
bash server/build.sh images
```

OS 7종(el8, el9, el10, debian12, debian13, ubuntu22.04, ubuntu24.04)과 아키텍처 2종(amd64, arm64)으로 이미지 14개를 만듭니다. 이미지 이름은 `pg-xray-build:<OS>-<아키텍처>`입니다.
아키텍처는 `docker build --platform linux/<아키텍처>`로 고르며, 호스트와 다른 아키텍처는 에뮬레이션으로 돌아 훨씬 느립니다.

```bash
bash server/build.sh images --os el9,ubuntu24.04 --arch amd64     # 일부만
```

```bash
bash server/build.sh images --pg 15,16,17,18,19                   # 포함할 PostgreSQL 주 버전 (기본 16,18)
```

릴리스 워크플로(`.github/workflows/release.yml`)는 지원하는 15~19를 모두 넣습니다.

이미지를 다른 기계(폐쇄망 등)로 옮길 때:

```bash
bash server/build.sh save-images /media/usb/images
```

```bash
bash server/build.sh load-images /media/usb/images
```

`server/build.sh list`로 어떤 이미지가 있는지 봅니다.

## 2. 소스 묶음 (버전마다)

```bash
bash server/build.sh bundle --out dist
```

현재 커밋(HEAD)으로 `dist/src/pg-xray-<버전>-src.tar.gz`를 만듭니다. 커밋하지 않은 변경은 들어가지 않습니다.
`pro-server/`는 넣지 않습니다(`--pro`면 넣고 이름이 `pg-xray-pro-<버전>-src.tar.gz`). 크레이트를 내려받으므로 이 단계는 네트워크가 필요합니다.

## 3. 패키지

```bash
bash server/build.sh package --out dist --src dist/src/pg-xray-0.1.0-src.tar.gz
```

- `--src`를 빼면 HEAD로 소스 묶음을 먼저 만듭니다.
- `--jobs N`: 동시에 컴파일하는 수를 줄입니다. DuckDB는 작업 하나에 메모리 약 1GB가 필요하므로, 도커 메모리가 작으면(예: 6GB) `--jobs 2`로 줄입니다.
- `--os`, `--arch`, `--pg`로 일부만 만듭니다. `--pg`는 이미지에 들어 있는 주 버전 중에서 고릅니다.

결과는 `<out>/<아키텍처>/<OS>/`에 놓이고, 폴더마다 `SHA256SUMS`가 생깁니다.

```
dist/
  amd64/el9/        pg-xray-0.1.0-1.el9.x86_64.rpm
                    pg_xray_16-0.1.0-1.el9.x86_64.rpm  pg_xray_18-0.1.0-1.el9.x86_64.rpm
  arm64/ubuntu24.04/ pg-xray_0.1.0-1~ubuntu24.04_arm64.deb
                    postgresql-16-pg-xray_0.1.0-1~ubuntu24.04_arm64.deb  postgresql-18-pg-xray_…
```

컨테이너와는 호스트 폴더를 공유하지 않습니다. 소스 묶음은 표준 입력으로 넣고, 결과는 `docker cp`로 꺼냅니다.

## 패키지 내용

| 패키지 | 설치되는 것 |
|---|---|
| `pg-xray` (rpm), `pg-xray` (deb) | `/usr/bin/pg-xray`, `/usr/lib/systemd/system/pg-xray.service`, `/etc/pg-xray/pg-xray.env`(설정, 업그레이드 때 덮어쓰지 않음), `/var/lib/pg-xray`(0700), 시스템 계정 `pg-xray`, 문서 `/usr/share/doc/pg-xray` |
| `pg_xray_<N>` (rpm, PGDG 경로 `/usr/pgsql-<N>`) | `pg_xray.so`, `pg_xray.control`, `pg_xray--<버전>.sql`. `postgresql<N>-server`에 의존 |
| `postgresql-<N>-pg-xray` (deb, `/usr/lib/postgresql/<N>`, `/usr/share/postgresql/<N>`) | 같은 파일. `postgresql-<N>`에 의존 |

업그레이드하면 서버는 실행 중일 때만 다시 시작합니다(`try-restart`). 지우면 서비스를 멈추고 끄지만, `/var/lib/pg-xray`의 데이터와 `pg-xray` 계정은 남깁니다.

## Pro 패키지

`--pro`는 `pro-server/` 소스(공개하지 않음)가 옆에 있을 때만 동작합니다. `pg-xray-pro` 패키지는 `pg-xray`와 서비스(`pg-xray.service`), 설정(`/etc/pg-xray`), 데이터(`/var/lib/pg-xray`)를 같이 쓰고 서로 충돌(Conflicts)합니다.
`dnf swap pg-xray pg-xray-pro`나 `apt install ./pg-xray-pro_….deb`로 바꿔 끼우면 설정과 서비스 켜짐 상태가 이어지고, 돌던 서비스는 새 실행 파일로 재시작합니다.
(빠지는 패키지는 상대 실행 파일이 있거나 deb의 `remove in-favour`일 때 서비스를 끄지 않고, 들어오는 패키지가 rpm `%posttrans` / deb `postinst`에서 재시작합니다.)

## 릴리스 빌드

태그는 둘 중 하나로 올립니다. GitHub의 **Actions › tag › Run workflow**에 버전(예: `0.1.0`)을 넣으면 main의 최신 커밋에 `v<버전>` 태그를 만들고 아래 빌드까지 이어서 합니다(휴대폰 브라우저로도 됨). 컴퓨터에서는 `git tag -a v0.1.0 -m "PG X-Ray 0.1.0" && git push origin v0.1.0`.

`v<버전>` 태그(서버 `Cargo.toml`의 버전과 같아야 함)를 올리면 GitHub Actions가 OS 7종 × 아키텍처 2종(arm64는 arm64 실행기에서 직접)을 이 스크립트로 만들고, 패키지와 `SHA256SUMS`를 그 태그의 **초안** 릴리스에 붙입니다. 초안은 관리자가 확인하고 Publish를 눌러야 공개됩니다.
Actions의 Run workflow로 돌리면 고른 OS·아키텍처만 만들어 워크플로 결과물로만 남깁니다. 패키징을 바꾼 풀 리퀘스트에서는 el9·ubuntu24.04 amd64만 만들어 봅니다.

- 릴리스 빌드는 링크 단계 최적화(LTO)를 하고 심볼을 지웁니다. 확장 `.so`도 심볼을 지웁니다.
