# 설치

PG X-Ray는 두 부분으로 되어 있고, 각각 패키지(rpm/deb) 하나로 설치합니다.

1. **확장 패키지 `pg_xray`**: 감시할 PostgreSQL 안에서 돕니다. 대기 상태와 통계를 공유 메모리에 모읍니다. PostgreSQL 주 버전마다 따로 있습니다.
2. **서버 패키지 `pg-xray`**: 확장을 읽어 판정하고 웹 화면을 냅니다. DB 서버와 같은 기계여도, 다른 기계여도 됩니다.

## 1. 요구 사항

| 항목 | 내용 |
|---|---|
| PostgreSQL | 15.x~19.x ([문제 해결 › PostgreSQL 버전](troubleshooting.md#postgresql-버전) 참고), `shared_preload_libraries`를 바꾸고 재시작할 수 있어야 함(못 하면 [확장 없이 쓰기](../../README.md#확장-없이-쓰기-rds-같은-관리형-db)) |
| 확장 설치 | DB 서버의 root (패키지 설치) |
| 서버 | Linux x86_64/arm64, 메모리 256MB 이상(메모리 기록을 늘리면 그만큼 더) |
| 네트워크 | 서버 → PostgreSQL(5432), 브라우저 → 서버(기본 8080) |

## 2. 확장 설치 (DB 서버)

PostgreSQL 주 버전에 맞는 확장 패키지를 설치합니다. 파일은 그 PostgreSQL의 `pkglibdir`와 `sharedir/extension`에 들어갑니다.
확장 이름은 PostgreSQL 버전과 관계없이 `pg_xray`입니다.

```bash
sudo dnf install ./<확장 패키지>.rpm      # RHEL/Rocky
```

```bash
sudo apt install ./<확장 패키지>.deb      # Debian/Ubuntu
```

`postgresql.conf`에 추가합니다.

```
shared_preload_libraries = 'pg_xray'      # 이미 다른 것이 있으면 쉼표로 덧붙임
xray.database = 'postgres'                  # 수집기가 접속할 DB
```

PostgreSQL을 재시작하고, `xray.database`에 적은 DB에서 확장을 만듭니다.

```bash
sudo systemctl restart postgresql-18          # RHEL/Rocky (PGDG): 서비스 이름에 주 버전이 붙음
```

```bash
sudo systemctl restart postgresql@18-main     # Debian/Ubuntu
```

```sql
CREATE EXTENSION pg_xray;
SELECT * FROM xray_status();   -- 수집기가 돌고 있는지 확인
```

### 모니터링 계정

확장 함수는 `pg_monitor` 역할에만 열려 있습니다. 슈퍼유저 대신 전용 계정을 만드세요.

```sql
CREATE ROLE xray_mon LOGIN PASSWORD '긴 비밀번호';
GRANT pg_monitor TO xray_mon;
```

화면에서 수집 설정(주기·프리셋)까지 바꾸려면 다음도 줍니다(선택).

```sql
GRANT ALTER SYSTEM ON PARAMETER xray.session_sample_interval_ms, xray.proc_cpu_interval_ms,
  xray.sample_interval_ms, xray.stats_interval_ms, xray.slow_stats_interval_ms,
  xray.cpu_budget_percent, xray.track_planning, xray.track_execution,
  xray.plan_capture, xray.plan_slow_ms, xray.plan_mask_literals TO xray_mon;
GRANT EXECUTE ON FUNCTION pg_reload_conf() TO xray_mon;
```

`pg_hba.conf`에서 서버의 주소가 `xray_mon`으로 접속할 수 있게 하세요(가능하면 `hostssl … scram-sha-256`).

## 3. 서버 설치

```bash
sudo dnf install ./<서버 패키지>.rpm      # RHEL/Rocky
```

```bash
sudo apt install ./<서버 패키지>.deb      # Debian/Ubuntu
```

설치하면 `pg-xray` 시스템 계정, `/usr/bin/pg-xray`, `/etc/pg-xray/pg-xray.env`(설정), `/var/lib/pg-xray`(데이터), systemd 서비스 `pg-xray`가 생깁니다. 이미 있는 `/etc/pg-xray/pg-xray.env`는 덮어쓰지 않습니다.

## 4. 시작하고 첫 관리자 만들기

```bash
sudo systemctl enable --now pg-xray
```

기본으로 웹 화면은 이 기계에서만(`127.0.0.1:8080`) 열립니다. 다른 PC에서 접속하려면 `/etc/pg-xray/pg-xray.env`에 `XRAY_LISTEN=0.0.0.0:8080`을 넣고 재시작하거나, 우선 SSH 터널(`ssh -L 8080:127.0.0.1:8080 <서버>`)로 들어가 화면에서 바꿉니다.

브라우저로 열면 계정이 없으므로 **첫 관리자 만들기** 화면이 나옵니다. 초기 설정 코드는 다음 중 하나로 봅니다.

```bash
sudo cat /var/lib/pg-xray/setup-code.txt
```

```bash
sudo journalctl -u pg-xray | grep "setup code"
```

## 5. 화면에서 설정

로그인한 뒤 왼쪽 메뉴의 **설정**에서 합니다.

1. **연결**: 감시할 PostgreSQL의 호스트, 포트, DB, 계정(`xray_mon`), 비밀번호, sslmode를 넣고 **연결 시험** → **연결 저장**.
2. **서버**: 다른 PC에서 접속한다면 주소를 `0.0.0.0:8080`으로, HTTPS 인증서·키 파일 경로를 넣습니다.
3. 위에 나오는 **지금 재시작**을 누릅니다. 몇 초 뒤 화면이 다시 뜨고 엔진 지도에 세션이 보여야 합니다.

화면 읽는 법과 자주 하는 일(느린 이유 보기, 지난 순간 재생, 세션 따라가기)은 [화면과 판정 읽기](guide.md#자주-하는-일)에 있습니다.

화면에서 저장한 값은 `/var/lib/pg-xray/settings.json`(서버 계정만 읽기 가능)에 남고, `pg-xray.env`의 같은 설정보다 우선합니다.
환경 변수로 하고 싶다면 `pg-xray.env`에 `PG_DSN`, `XRAY_LISTEN`, `XRAY_TLS_CERT`/`XRAY_TLS_KEY`를 적어도 됩니다. `PG_DSN`의 비밀번호는 `password=`로 넣습니다(`.pgpass`와 `PGPASSWORD`는 읽지 않음).

여러 대를 감시하려면 [운영 › 여러 인스턴스](operations.md#여러-인스턴스)를 보세요.

## 6. 점검

설정이 맞는지 명령으로도 확인할 수 있습니다. 데이터 폴더, 화면 설정, 계정, HTTPS, 알림, 그리고 각 PostgreSQL 연결과 `pg_monitor` 권한, 확장 버전을 봅니다.

```bash
sudo -u pg-xray sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config'
```

상태 확인용 주소 `/healthz`는 로그인 없이 200/503을 돌려주므로 로드밸런서나 감시 도구에 쓸 수 있습니다.

## 7. 업그레이드

1. **확장**: 새 확장 패키지로 업그레이드(`dnf upgrade` / `apt install`) → PostgreSQL 재시작 → `ALTER EXTENSION pg_xray UPDATE;`
   재시작을 미뤄야 하면 서버만 먼저 올려도 됩니다. 새 확장에만 있는 지표는 확장을 올린 뒤부터 보입니다.
2. **서버**: 새 서버 패키지로 업그레이드합니다. 돌고 있던 서비스는 패키지가 새 버전으로 재시작합니다.

## 8. 제거

```bash
sudo dnf remove pg-xray       # RHEL/Rocky: 데이터는 남음, 바꾼 설정은 pg-xray.env.rpmsave로 남음
```

RHEL/Rocky에서 지우면 rpm이 고친 `/etc/pg-xray/pg-xray.env`를 `/etc/pg-xray/pg-xray.env.rpmsave`로 바꿔 둡니다. 다시 설치한 뒤 그 파일을 `pg-xray.env`로 되돌리세요. 화면에서 저장한 설정(`/var/lib/pg-xray/settings.json`)과 계정은 그대로 남습니다.

```bash
sudo apt remove pg-xray       # Debian/Ubuntu: 데이터와 설정은 남음 (purge면 함께 지움)
```

확장은 `DROP EXTENSION pg_xray;` 후 `shared_preload_libraries`에서 빼고 재시작한 다음 확장 패키지를 지웁니다.
