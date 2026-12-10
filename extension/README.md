# pg_xray

PostgreSQL 안에서 세션의 대기 상태, 프로세스별 CPU, 엔진 통계를 짧은 간격으로 모으는 확장입니다. 모은 값은 공유 메모리 링에 쌓이고, 읽는 쪽이 SQL 함수로 가져갑니다. PG X-Ray 모니터링 서버가 이 확장의 데이터로 지금의 병목을 판정합니다.

- 버전: **0.1.0** (첫 공개 버전)
- PostgreSQL: **18**, **16** (15·17·19는 빌드만 확인). 이름은 어느 버전이든 `pg_xray`이고, PostgreSQL 주 버전마다 따로 빌드합니다.
- 운영체제: Linux (호스트 CPU·메모리·디스크와 프로세스별 CPU는 `/proc`에서 읽습니다)
- 라이선스: Apache License 2.0

## 무엇을 모으나

| 함수 | 내용 |
|---|---|
| `xray_drain(epoch, last_seq)` | 지표 배열(연결, 대기 종류별 세션 수, I/O, WAL, 체크포인트, 복제, SLRU, 호스트 CPU, 플래닝·파싱·실행 시간 등). `last_seq` 이후의 것만 돌려줍니다 |
| `xray_session_drain(epoch, last_seq)` | 프로세스마다 대기 이벤트가 바뀐 순간(기본 50 ms마다 공유 메모리에서 읽고, 바뀐 것만) |
| `xray_session_cpu()` | 프로세스별 CPU 시간과 CPU 대기 시간(`/proc/<pid>/stat`, `schedstat`) |
| `xray_host()` | 호스트 메모리, cgroup 한도, 스왑, 파일 시스템 |
| `xray_plan_current()`, `xray_plan_drain(...)`, `xray_plan_forget()` | 오래 도는 최상위 문장의 실행 계획 지문과 계획 |
| `xray_status()` | 수집기 상태: 적용 중인 간격, 수집기의 CPU 사용 비율, 간격을 늘린 배수, 표본 수 |

- 지표 배열의 순서는 [`src/metrics.rs`](crates/pg_xray/src/metrics.rs)의 `MetricId`입니다. 이 순서가 읽는 쪽과의 약속이라, 새 지표는 끝에만 추가합니다.
- 모든 함수는 PUBLIC 권한을 빼고 `pg_monitor` 역할에만 엽니다.
- 수집은 백그라운드 워커 하나가 합니다. 그 워커의 CPU 사용이 `xray.cpu_budget_percent`(기본: 전체 CPU의 5%)를 넘으면 모든 간격을 늘려 맞춥니다.

## 설정

`postgresql.conf`에 넣고, `xray.database` 외에는 `SELECT pg_reload_conf();`로 바로 반영됩니다.

| 설정 | 기본 | 내용 |
|---|---|---|
| `xray.database` | `postgres` | 수집기가 접속하는 DB (재시작 필요) |
| `xray.sample_interval_ms` | 250 | 세션·대기 지표 간격 |
| `xray.session_sample_interval_ms` | 50 | 프로세스별 대기 이벤트를 읽는 간격 (0: 끔) |
| `xray.stats_interval_ms` | 2000 | I/O·WAL·체크포인트·아카이브·복제 간격 |
| `xray.slow_stats_interval_ms` | 10000 | SLRU, `pg_stat_statements` 간격 |
| `xray.proc_cpu_interval_ms` | 1000 | 프로세스별 CPU를 읽는 간격 |
| `xray.cpu_budget_percent` | 5 | 수집기 CPU 상한(전체 CPU의 %) |
| `xray.track_planning`, `xray.track_execution` | on | 플래닝·파싱, 실행 시간 측정 |
| `xray.plan_capture` | on | 오래 도는 문장의 실행 계획 지문 |
| `xray.plan_slow_ms` | 1000 | 계획을 남기는 기준 시간 |
| `xray.plan_mask_literals` | on | 계획 안의 상수 값 가리기 |

## 설치

운영 서버에는 **확장 패키지**(rpm/deb)로 설치합니다. PostgreSQL 주 버전마다 패키지가 따로 있고, 해당 버전의 PostgreSQL 서버가 먼저 설치되어 있어야 합니다(PGDG 저장소 기준).

| 배포판 | 패키지 이름 | 설치 위치 |
|---|---|---|
| RHEL/Rocky 8·9·10 | `pg_xray_18-0.1.0-1.el9.x86_64.rpm` | `/usr/pgsql-18/` |
| Debian 12·13, Ubuntu 22.04·24.04 | `postgresql-18-pg-xray_0.1.0-1~debian12_amd64.deb` | `/usr/lib/postgresql/18/`, `/usr/share/postgresql/18/` |

```bash
sudo dnf install ./pg_xray_18-0.1.0-1.el9.x86_64.rpm
```

패키지는 파일만 놓습니다. 아래 설정과 재시작, `CREATE EXTENSION`은 직접 합니다.

`postgresql.conf`에 추가합니다(이미 `shared_preload_libraries`가 있으면 쉼표로 덧붙임).

```
shared_preload_libraries = 'pg_xray'
xray.database = 'postgres'
```

재시작합니다(RHEL 계열 PGDG: `postgresql-18`, Debian/Ubuntu: `postgresql`).

```bash
sudo systemctl restart postgresql-18
```

`xray.database`에 적은 DB(기본 `postgres`)에서 슈퍼유저로 확장과 모니터링 계정을 만듭니다.

```sql
CREATE EXTENSION pg_xray;
SELECT * FROM xray_status();   -- 결과가 나오면 수집기가 돌고 있는 것입니다

CREATE ROLE xray_mon LOGIN PASSWORD '긴 비밀번호';
GRANT pg_monitor TO xray_mon;
```

모니터링 서버의 화면에서 수집 주기까지 바꾸려면 다음도 줍니다(선택).

```sql
GRANT ALTER SYSTEM ON PARAMETER xray.session_sample_interval_ms, xray.proc_cpu_interval_ms,
  xray.sample_interval_ms, xray.stats_interval_ms, xray.slow_stats_interval_ms,
  xray.cpu_budget_percent, xray.track_planning, xray.track_execution,
  xray.plan_capture, xray.plan_slow_ms, xray.plan_mask_literals TO xray_mon;
GRANT EXECUTE ON FUNCTION pg_reload_conf() TO xray_mon;
```

## 동작 검사

설치 후 수집기와 함수가 제대로 도는지 확인합니다(슈퍼유저).

```bash
sudo -u postgres PGURI=postgres:///postgres bash scripts/verify.sh
```

`scripts/load.sh`는 판정을 확인할 때 쓰는 시험 부하입니다(`lock`, `cpu`, `temp`, `idle`, `all`). 운영 DB에서는 쓰지 마세요.

```bash
sudo -u postgres sh scripts/load.sh lock
```

## 개발 빌드

개발과 시험용입니다. 준비물(DB 서버가 아니어도 PostgreSQL 서버 헤더가 있으면 됨):

- Rust: `curl https://sh.rustup.rs -sSf | sh` (일반 사용자로)
- C 컴파일러, clang, pkg-config, PostgreSQL 서버 헤더

  ```bash
  sudo apt install build-essential clang libclang-dev pkg-config postgresql-server-dev-18
  ```

  RHEL 계열: `sudo dnf install gcc clang clang-devel pkgconf postgresql18-devel` (PGDG 저장소)

`pg_config`는 대상 PostgreSQL의 것을 줍니다(Debian/Ubuntu: `/usr/lib/postgresql/18/bin/pg_config`, PGDG RPM: `/usr/pgsql-18/bin/pg_config`).

```bash
bash scripts/build.sh /usr/lib/postgresql/18/bin/pg_config
```

처음에는 cargo-pgrx 설치까지 해서 10–15분 걸립니다. 결과는 `out/pg18/`에 생깁니다. PostgreSQL 15·17·19도 빌드되지만 실제 서버 검증은 16·18만 했습니다. 시험 서버에 올려 보려면 `pg_xray.so`를 `pg_config --pkglibdir`에, `.control`과 `.sql` 파일을 `pg_config --sharedir`의 `extension/`에 복사합니다.

## 서버가 다른 기계에 있다면

`pg_hba.conf`에 서버 주소에서 `xray_mon`이 들어올 수 있게 한 줄 넣고(`host postgres xray_mon <서버IP>/32 scram-sha-256`), `listen_addresses`를 확인한 뒤 `SELECT pg_reload_conf();`.

## 제거

```sql
DROP EXTENSION pg_xray;
```

그 뒤 `shared_preload_libraries`에서 빼고 재시작합니다.

## 라이선스

[Apache License 2.0](LICENSE). 저작권 고지는 [NOTICE](NOTICE), `pg_xray.so`에 링크되는 오픈소스 구성요소의 고지와 라이선스 전문은 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)에 있습니다.
