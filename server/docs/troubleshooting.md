# 문제 해결

먼저 점검 명령을 실행하세요. 대부분의 원인을 한 줄로 알려 줍니다.

```bash
sudo -u pg-xray sh -c 'set -a; . /etc/pg-xray/pg-xray.env; set +a; pg-xray check-config'
```

## 서버가 시작하지 않음

| 로그 | 원인과 조치 |
|---|---|
| `… settings.json …: settings made in the UI are not applied` | 데이터 폴더의 `settings.json`이 깨졌습니다. 고치거나 지우면(화면 설정이 사라지고 환경 변수로 돌아감) 됩니다 |
| `Address already in use` | 8080을 다른 프로그램이 씁니다. `XRAY_LISTEN`을 바꾸세요 |
| `sslcert (client certificates) is not supported yet` | PostgreSQL 클라이언트 인증서 접속은 아직 지원하지 않습니다. 비밀번호(scram) 인증을 쓰세요 |

## 로그인

- **처음인데 로그인 화면만 나옴**: 계정 파일에 계정이 있는 것입니다. 첫 관리자 만들기는 계정이 하나도 없을 때만 나옵니다.
- **초기 설정 코드를 모름**: 서버 로그의 `setup code` 줄, 또는 데이터 폴더의 `setup-code.txt`를 보세요. 서버를 다시 시작하면 새 코드가 나옵니다.
- **관리자 비밀번호를 잊음**: 서버 기계에서 `pg-xray user passwd <아이디>`로 바꿉니다([운영 › 계정](operations.md#계정)).
- **화면 설정 때문에 서버가 안 뜸**(예: 잘못된 주소·인증서): 데이터 폴더의 `settings.json`에서 그 줄을 지우고 시작하세요.

## 화면에 "연결 끊김"

- 서버가 PostgreSQL에 접속하지 못합니다. 2초마다 다시 시도합니다.
- `check-config`의 PostgreSQL 항목, `pg_hba.conf`, 방화벽, 비밀번호를 확인하세요.

## 화면에 아무 세션도 없음 / "확장 없음"

확장 없이도 세션, 병목 판정, 알림은 나옵니다([README › 확장 없이 쓰기](../../README.md#확장-없이-쓰기-rds-같은-관리형-db)). 확장을 쓰려는데 안 잡힌다면:

- `CREATE EXTENSION pg_xray;`를 `xray.database`에 적은 DB에서 했는지, 서버의 `PG_DSN`이 **같은 DB**를 가리키는지 확인하세요.
- `SHOW shared_preload_libraries;`에 `pg_xray`이 있어야 합니다. 바꾼 뒤에는 PostgreSQL **재시작**이 필요합니다.
- 모니터링 계정에 `pg_monitor`가 있어야 합니다: `GRANT pg_monitor TO xray_mon;`

## "permission denied for function xray_…"

모니터링 계정에 `pg_monitor`가 없습니다. 위와 같이 주세요.

## 판정이 늘 "정상"인데 앱은 느림

- 앱이 DB를 기다리는 것이 아니라 DB가 앱을 기다리는 상황일 수 있습니다(클라이언트 대기는 DB 시간에 넣지 않음). 엔진 지도의 클라이언트 노드에 세션이 몰려 있는지 보세요.
- 짧은(50ms 미만) 대기는 샘플에 잡히지 않을 수 있습니다. **설정 › 수집**에서 **상세** 프리셋으로 바꿔 보세요.

## 장애 구간이 늦게 열리거나 늦게 닫힘

10초 평균으로 판정하므로 몇 초 늦는 것이 정상입니다(예: 20초 락 → 약 2초 뒤 시작, 7초 뒤 끝으로 기록).

## 알림이 오지 않음

- 관리자로 로그인해 `GET /api/alerts`를 열면 설정 문제와 최근 전송 결과(보냄·실패·반복 억제·무음)가 보입니다.
- `POST /api/alerts/test`로 시험 메시지를 보내 채널별 결과를 확인하세요.
- `min_peak_aas`, `classes`, `repeat_after_min`, 무음 시간에 걸리지 않았는지 보세요.
- PostgreSQL이 꺼졌을 때는 `down_after_s`(기본 15초)가 지나야 연결 끊김 알림이 갑니다. `"availability": false`면 보내지 않습니다.

## 수집이 DB에 주는 부담

`SELECT * FROM xray_status();`에서 수집기 CPU와 자동으로 늘린 배율을 봅니다. 상한(`xray.cpu_budget_percent`, 기본 5%)을 넘으면 수집기가 스스로 주기를 늘립니다.
더 줄이려면 **설정 › 수집**에서 **가볍게** 프리셋을 고르세요.

## PostgreSQL 버전

- **18**: 기본 대상입니다.
- **16**: 지원합니다. 16용 배포본(`pg_xray_16-…rpm`, `postgresql-16-pg-xray_…deb`)을 쓰세요. 검증 27개 항목과 부하 회귀 5개가 모두 통과했습니다.
  18에만 있는 것은 빠집니다: 비동기 I/O 진행 수(`pg_aios`), 복제 슬롯의 쉬기 시작한 시각, 대기 이벤트 설명 목록(`pg_wait_events`, 17+).
  I/O 바이트는 `pg_stat_io`의 횟수 × 블록 크기로, 체크포인트 횟수는 `pg_stat_bgwriter`에서 읽습니다.
- **15·17·19**: 지원합니다. 확장 검증 항목(`scripts/verify.sh`)과 락 부하의 판정·장애 구간·알림을 실제 서버에서 확인했습니다. 부하 회귀 5개는 16·18에서만 돌렸습니다. 15는 `pg_stat_io`가 없어 I/O를 `pg_stat_database`와 `pg_stat_bgwriter`로 셉니다.
- CI(`.github/workflows/ci.yml`)가 풀 리퀘스트마다 15~19 모두에서 확장을 빌드하고 `verify.sh`를 돌립니다. 릴리스 패키지도 15~19를 만듭니다.

## 자주 묻는 질문

**DB 서버에 감시 서버(pg-xray)를 같이 둬도 되나요?**
됩니다. 서버 자체 CPU는 실측 코어 하나의 1% 안팎입니다. 다만 DB가 멈추면 화면도 같이 못 볼 수 있으니 여러 대를 본다면 별도 기계를 권합니다.

**대기 서버(standby)에도 붙일 수 있나요?**
네. 확장을 똑같이 설치하고(`CREATE EXTENSION`은 주 서버에서 하면 복제됨), 서버를 대기 서버에 접속시키면 복제 수신·재생 상태도 점검합니다.

**쿼리 내용이 저장되나요?**
디스크에는 저장하지 않습니다. 서버 메모리에 최근 기록(기본 5분)만 두고, 문자열·숫자 값은 수집할 때 `?`로 바뀝니다.

**지난 5분보다 이전을 보고 싶어요.**
**설정 › 수집**의 메모리 기록을 늘립니다(분으로 최대 180, 또는 MB로). 기록은 메모리에만 있어 서버를 재시작하면 처음부터 다시 쌓입니다.

**인터넷 연결이 필요한가요?**
아니요. 모든 기능이 오프라인으로 동작합니다. 알림을 외부(Slack 등)로 보낼 때만 그 주소로 나갑니다.
