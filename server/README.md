# PG X-Ray 서버 `pg-xray`

확장(`pg_xray`)을 읽어 병목을 판정하고 웹 화면을 내는 실행 파일입니다(버전 0.1.0). DB 서버와 같은 기계여도, 다른 기계여도 됩니다.
웹 화면은 실행 파일 안에 들어 있습니다.

- 실시간 판정, 엔진 지도, 세션, 재생, 세션 분석은 서버가 인스턴스마다 메모리에 둔 최근 기록(기본 5분) 안에서 움직입니다.
  기록 길이는 분(`XRAY_MEMORY_MINUTES`) 또는 크기(`XRAY_MEMORY_MB`)로 늘립니다. 기록은 디스크에 저장하지 않습니다.
- 인스턴스는 5대까지 감시합니다.

## 설치 (운영 서버)

서버 패키지(rpm/deb) 하나로 설치합니다. 자세한 순서는 [docs/install.md](docs/install.md)에 있습니다.

```bash
sudo dnf install ./pg-xray-0.1.0-1.el9.x86_64.rpm
```

```bash
sudo systemctl enable --now pg-xray
```

- 패키지는 실행 파일(`/usr/bin/pg-xray`), systemd 유닛(`pg-xray.service`), 설정 파일(`/etc/pg-xray/pg-xray.env`), 데이터 폴더(`/var/lib/pg-xray`), 서비스 계정 `pg-xray`를 설치합니다.
- 설치만으로 서비스가 켜지지는 않습니다. `enable --now`로 켭니다. 업그레이드하면 돌던 서비스는 새 버전으로 재시작되고, 제거하면 멈추고 데이터 폴더는 남습니다.
- 웹 화면은 기본으로 `127.0.0.1:8080`에서만 열립니다. 처음 열면 **첫 관리자 만들기** 화면이 나오고, 초기 설정 코드는 로그와 `/var/lib/pg-xray/setup-code.txt`에 있습니다.
- 감시할 PostgreSQL 연결은 화면의 **설정**에서 넣습니다.

### 환경 변수 (`/etc/pg-xray/pg-xray.env`)

화면에서 넣는 값보다 먼저 적용됩니다. 보통은 비워 두고 화면에서 설정합니다.

| 변수 | 내용 |
|---|---|
| `XRAY_LISTEN` | 웹 주소 (기본 `127.0.0.1:8080`) |
| `XRAY_DATA_DIR` | 데이터 폴더 (계정, 설정, 감사 로그) |
| `PG_DSN` | 감시할 PostgreSQL (`host=… port=… dbname=… user=… password=…`) |
| `XRAY_TLS_CERT`, `XRAY_TLS_KEY` | HTTPS 인증서와 키 |
| `XRAY_TRUSTED_PROXIES` | 리버스 프록시 주소 |
| `XRAY_MEMORY_MINUTES` | 인스턴스마다 메모리에 두는 기록 (분, 기본 5, 최대 180) |
| `XRAY_MEMORY_MB` | 메모리 기록을 크기로 지정 (MB, 0이면 분으로) |
| `RUST_LOG` | 로그 수준 (기본 `info`) |

## 구성

| 경로 | 내용 |
|---|---|
| `build.sh` | 패키지 빌드 (도커). 서버와 확장 패키지를 OS·아키텍처별로 만듭니다 |
| `packaging/` | 빌드 환경 이미지, 컨테이너 안 스크립트, 패키지에 들어가는 서비스·설정 파일 |
| `crates/xray-server` | 서버 (라이브러리 `xray_server`와 실행 파일). 확장 지점은 `src/addon.rs`, `src/store.rs` |
| `crates/xray-protocol` | 확장과 주고받는 지표 순서 |
| `crates/xray-langc` | 화면 문구(`lang/*.toml`)를 빌드할 때 읽는 도구 |
| `web/`, `lang/` | 웹 화면, 화면 문구 |
| `docs/` | 사용자 문서 |

## 패키지 빌드

도커만 있으면 됩니다. 빌드 환경 이미지는 버전과 무관하게 OS·아키텍처별로 한 번 만들어 두고, 버전마다 소스 묶음을 넣어 패키지를 만듭니다.

```bash
bash ./build.sh images
```

```bash
bash ./build.sh --out /srv/packages
```

- 결과는 `/srv/packages/<아키텍처>/<OS>/`에 서버 패키지 하나와 PostgreSQL 주 버전별 확장 패키지, `SHA256SUMS`로 놓입니다.
- `--os el9,debian12`, `--arch amd64`, `--pg 18`로 일부만 만들 수 있습니다. 다른 아키텍처는 `--platform` 에뮬레이션으로 빌드합니다.
- 도커 메모리가 8GB 이하면 `--jobs 2`(4GB면 `--jobs 1`)로 동시 컴파일 수를 줄입니다. 그렇지 않으면 빌드가 멈출 수 있습니다.
- 오프라인 반입: `bash build.sh save-images DIR`로 이미지를, `bash build.sh bundle --out DIR`로 소스 묶음을 만들어 옮긴 뒤 `load-images`와 `--src`로 씁니다.

자세한 내용은 [packaging/README.md](packaging/README.md)에 있습니다.

## 화면 문구와 언어

화면과 알림의 문구는 모두 `lang/language.toml`에 언어별로 있습니다. 맨 위 `languages`에 언어 목록이 있고(첫 번째가 기본),
문구마다 `키.ko = "…"`, `키.en = "…"`처럼 언어별로 한 줄씩 씁니다. 고친 뒤 다시 빌드하면 반영됩니다.

- 언어 추가: `languages`에 `{ code = "en", name = "English" }`를 넣고 문구에 `.en` 줄을 더합니다. 아직 번역하지 않은 문구는 기본 언어로 나옵니다.
- 언어 바꾸기: 관리자가 **설정 › 화면**에서 고르면 서버 전체에 바로 적용됩니다(서버 설정 파일에 저장).
- `{name}` 같은 자리 표시는 모든 언어에서 그대로 두세요.

## 정보 보호

관리자가 **설정 › 보안**에서 바꾸며, 서버 전체에 바로 적용됩니다(서버 설정 파일에 저장). 자세한 내용은 [운영 문서](docs/operations.md#정보-보호)에 있습니다.

- **SQL 문장**: 실행 중인 SQL의 문자열·숫자 값은 수집할 때 `?`로 바뀝니다. 화면, 저장소, CSV에도 바뀐 문장만 남습니다(`show_sql`).
- **주소**: IP와 포트는 기본으로 숨깁니다. 숨김 상태에서는 세션 접속 주소를 수집하지 않고, 복제 상대 주소는 API에서도 가명(`host-…`)으로 보냅니다(`show_addr`).
- **자동 로그아웃**: 입력 없이 30분이 지나면 로그아웃됩니다. 0이면 끕니다(`idle_minutes`).
- **신뢰할 프록시**: 리버스 프록시 뒤에서는 그 주소를 적어야 실제 접속 주소와 HTTPS 여부가 반영됩니다(`trusted_proxies`, 또는 환경변수 `XRAY_TRUSTED_PROXIES`).

## 개발

Rust가 필요합니다.

```bash
cargo build --release -p xray-server
```

```bash
XRAY_DATA_DIR=./data XRAY_LISTEN=127.0.0.1:8080 target/release/pg-xray
```

처음 열면 **첫 관리자 만들기** 화면이 나옵니다. 초기 설정 코드는 로그(`setup code …`)와 `data/setup-code.txt`에 있습니다.
연결 등은 화면의 **설정**에서 넣습니다.

## 검사

```bash
cargo test --workspace
```

부하 회귀(락·CPU·임시 파일 판정과 서버 CPU, PostgreSQL 슈퍼유저 접속 필요):

```bash
XRAY_BIN=target/release/pg-xray PGURI=postgres://postgres@localhost:5432/postgres python3 scripts/load_regression.py
```

## 라이선스

[Apache License 2.0](LICENSE). 저작권 PG X-Ray Community, 포함된 오픈소스는 `THIRD_PARTY_NOTICES.txt`를 보세요.
