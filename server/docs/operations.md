# 운영

대부분의 설정은 왼쪽 메뉴의 **설정**에서 합니다([화면과 판정 읽기 › 설정](guide.md#설정)). 화면에서 저장한 값은 데이터 폴더(`/var/lib/pg-xray`)의 `settings.json`에 남고 환경 변수보다 우선합니다.
계정·알림 파일은 **바꾸면 바로 다시 읽으므로** 서버를 재시작할 필요가 없습니다. 환경 변수(`pg-xray.env`)를 바꿨을 때는 `sudo systemctl restart pg-xray`가 필요합니다.

## 계정

로그인은 항상 켜져 있습니다. 계정이 하나도 없으면 로그인 화면이 **첫 관리자 만들기**로 바뀝니다.
그때 묻는 **초기 설정 코드**는 서버 로그(`journalctl -u pg-xray | grep "setup code"`)와 데이터 폴더의 `setup-code.txt`에 있습니다. 서버를 볼 수 있는 사람만 첫 관리자를 만들 수 있게 하는 장치입니다.

그 뒤 계정은 **설정 › 계정**에서 추가·권한 변경·삭제하고, 각자 자기 비밀번호를 바꿉니다. 같은 일을 명령으로도 할 수 있습니다(아래).
계정 파일은 `XRAY_USERS_FILE`, 없으면 데이터 폴더의 `users.txt`입니다.

| 역할 | 할 수 있는 것 |
|---|---|
| `viewer` (보기) | 화면, 재생, 장애 구간, 세션 분석, 설정 값 보기, 내 비밀번호 |
| `admin` (관리) | 위 + 모든 설정 변경과 재시작, 계정 관리, 알림 시험, 감사 로그 보기 |

명령은 서버 계정으로 실행합니다(데이터 폴더의 `users.txt`를 씀).

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user list
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user add kim viewer
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user passwd kim
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user role kim admin
```

```bash
sudo -u pg-xray XRAY_DATA_DIR=/var/lib/pg-xray pg-xray user del kim
```

- 다른 파일을 쓰려면 `--file <경로>`를 붙입니다.
- 비밀번호는 10자 이상, 화면에 보이지 않게 입력받습니다. 파일에는 argon2 해시만 남습니다.
- 마지막 관리자는 지우거나 viewer로 바꿀 수 없습니다.
- 역할이나 비밀번호를 바꾸면 그 사람의 기존 로그인은 2초 안에 끊깁니다.
- 로그인은 최대 12시간 유지되고, 키보드·마우스 입력 없이 자동 로그아웃 시간(기본 30분)이 지나면 끝납니다. 로그인 쿠키는 브라우저를 닫으면 사라집니다.
- 한 주소에서 5번 틀리면 1분 잠기고, 계속 틀리면 최대 15분까지 늘어납니다. 한 계정에 여러 주소에서 합쳐 10번 틀려도 그 계정이 같은 방식으로 잠깁니다. 잠긴 동안에는 맞는 비밀번호도 거절됩니다.

## 정보 보호

**설정 › 보안**(관리자)에서 바꾸며, 서버 전체에 바로 적용됩니다. 값은 `settings.json`에 저장됩니다.

| 항목 | 기본 | 내용 |
|---|---|---|
| SQL 문장 (`show_sql`) | 값 가리기 | 실행 중인 SQL의 문자열·숫자 값(`'…'`, `$$…$$`, `42`)을 수집할 때 `?`로 바꿉니다. 화면과 실시간 연결에 바뀐 문장만 남습니다. 원문 보기는 켠 뒤 수집되는 문장부터 적용됩니다. |
| 주소 (`show_addr`) | 숨기기 | 세션의 접속 주소는 수집하지 않습니다. 복제 상대(스탠바이, 상위 서버, 구독)의 주소는 API와 실시간 연결에서도 `host-…` 가명으로 바꿔 보냅니다. 가명은 서버 프로세스마다 새로 정해지며, 같은 주소는 같은 가명이라 복제 구성도는 그대로 그려집니다. 상태 점검 문구에도 주소 대신 "(주소 숨김)"이 나옵니다. |
| 자동 로그아웃 (`idle_minutes`) | 30분 | 모든 탭에서 입력이 없으면 로그아웃합니다. 화면을 닫아 둔 로그인도 서버가 이 시간 뒤에 끊습니다. 0이면 끕니다(관제용 상황판). 5–720분. |
| 신뢰할 프록시 (`trusted_proxies`) | 없음 | 주소나 CIDR 목록입니다. 이 주소에서 온 요청만 `X-Forwarded-For`(실제 접속 주소)와 `X-Forwarded-Proto`(HTTPS)를 믿습니다. 로그인 잠금과 감사 로그가 실제 사용자 주소로 동작하고, HTTPS면 쿠키에 `Secure`와 HSTS가 붙습니다. 비어 있으면 환경변수 `XRAY_TRUSTED_PROXIES`를 씁니다. |

모든 응답에는 다른 사이트의 iframe 삽입 금지(`X-Frame-Options`, CSP `frame-ancestors`), 외부 스크립트 금지(CSP), `nosniff`, `Referrer-Policy: no-referrer`가 붙습니다. API 응답은 브라우저에 캐시되지 않습니다(`no-store`). HTTPS일 때는 HSTS도 붙습니다.

nginx 예:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
}
```

## 알림

`/var/lib/pg-xray/alerts.json`(또는 `XRAY_ALERTS_FILE`)을 만들면 켜집니다. Slack 예:

```json
{
  "utc_offset": "+09:00",
  "public_url": "https://xray.example.com:8080",
  "channels": [
    {"name": "ops", "kind": "slack", "url": "https://hooks.slack.com/services/..."}
  ],
  "rules": {"classes": [], "min_peak_aas": 1, "notify_close": true, "repeat_after_min": 30, "down_after_s": 15},
  "silences": [
    {"days": ["sun"], "from": "02:00", "to": "04:00", "utc_offset": "+09:00", "reason": "정기 점검"}
  ]
}
```

- 채널 종류: `slack`, `webhook`(JSON POST, `headers`로 인증 헤더), `email`(SMTP; 비밀번호는 `password_env`에 적은 환경 변수에서 읽음).
- 무엇을 보내나: 장애 구간의 시작·끝, 상태 점검 경고(새로 생김·위험으로 바뀜·6시간 뒤에도 남음·해소), PostgreSQL 연결 끊김과 다시 연결됨.
- 연결 끊김은 `down_after_s`(기본 15초) 동안 계속 연결하지 못하면 한 번 보냅니다. 재시작처럼 짧게 끊기면 보내지 않습니다. 다시 연결되면 `notify_close`일 때 끊겼던 시간과 함께 알립니다. 끄려면 `"availability": false`. 웹훅 본문의 `event`는 `down`, `up`입니다.
- `classes`를 비우면 모든 종류, `min_peak_aas`는 그 종류가 이 세션 수 이상일 때만, `repeat_after_min` 안에는 같은 종류를 다시 보내지 않습니다.
- 파일 권한은 `chmod 600`(서버 계정 소유)으로 두세요. 웹훅 주소도 비밀입니다.
- 관리자는 화면 또는 `POST /api/alerts/test`로 시험 메시지를 보낼 수 있습니다.

## 여러 인스턴스

화면에서: 한 대일 때는 **설정 › 연결 › 인스턴스 추가**, 두 대 이상이면 **전체 › 서버 관리 › 서버 추가**로 넣고 각각 이름을 붙인 뒤 저장하고 재시작합니다(5대까지).

파일로 하려면: `/etc/pg-xray/targets.json`을 만들고 `pg-xray.env`에 `XRAY_TARGETS=/etc/pg-xray/targets.json`을 넣습니다(`PG_DSN`은 지움).

```json
{"instances": [
  {"name": "orders",  "dsn_env": "ORDERS_DSN"},
  {"name": "billing", "dsn_env": "BILLING_DSN"}
]}
```

`ORDERS_DSN=...`, `BILLING_DSN=...`은 `pg-xray.env`에 적습니다. 연결 문자열을 파일에 직접 쓰지 않으면 비밀번호가 한곳에만 남습니다.
5대까지 감시합니다. 그보다 많이 적으면 앞에서부터 5대만 감시하고, 나머지는 감시하지 않는다고 로그와 화면에 알립니다.

두 대 이상이면 화면 위쪽에 서버 칩이 나옵니다. 칩마다 서버 색과 지금 상태 색(파랑 조용·초록 정상·주황 주의·빨강 위험, 기준은 [화면 읽기 › 판정](guide.md#판정))이 붙고, 누르면 그 서버의 엔진 지도로 갑니다(주소 `?instance=billing`).
**전체** 칩(`?view=all`)은 모든 서버를 한 화면에 보여 줍니다. 위에는 서버 색으로 겹친 DB 부하(CPU 대비 %, 최근 5분) 그래프가, 아래에는 서버별 카드(판정, 부하 게이지, 장애·경고 수, 작은 추이)가 있습니다.
여러 서버는 전체 보기의 **서버 관리**(관리자)에서 한곳에서 관리합니다.
- 서버마다 표시 이름·색(저장하면 바로 반영, 재시작 없음)과 연결 정보(호스트, 포트, DB, 계정, 비밀번호, sslmode)를 바꾸고 **연결 시험**을 할 수 있습니다.
- **서버 추가**와 **빼기**, 연결 정보 변경은 저장한 뒤 위에 나오는 **지금 재시작**으로 반영합니다.
- 각 서버 화면의 **설정 › 연결**에는 그 서버의 연결만 나옵니다.

## 백업

데이터는 `/var/lib/pg-xray`에 있습니다.

- `settings.json`, `criteria.json`, `layout.json` 등: 화면에서 저장한 설정, 판정 기준, 화면 배치.
- `audit.log`: 감사 로그. 지우거나 고치면 검증에서 드러납니다.
- `/etc/pg-xray/`: 설정, 계정.

```bash
sudo systemctl stop pg-xray && sudo tar czf pg-xray-backup.tgz /var/lib/pg-xray /etc/pg-xray && sudo systemctl start pg-xray
```

## 감사 로그

로그인·로그아웃·실패, 설정 변경, 계정 변경, 권한 없는 시도를 `/var/lib/pg-xray/audit.log`에 남깁니다.
각 줄이 앞 줄의 해시를 담아, 지우거나 고친 줄이 있으면 검증에서 드러납니다.

```bash
sudo pg-xray verify-audit /var/lib/pg-xray/audit.log
```

## 로그

```bash
journalctl -u pg-xray -f
```

자세한 로그가 필요하면 `pg-xray.env`에 `RUST_LOG=debug`를 넣고 재시작합니다(평소에는 `info`).
