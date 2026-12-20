# PG X-Ray

![PG X-Ray: pgbench와 락 시나리오가 도는 동안의 대시보드, 노드, 세션 분석](server/docs/images/demo.gif)

PostgreSQL의 DB 시간이 어디에 쓰이는지(CPU, I/O, 락, WAL 등) 보고 지금의 병목을 판정하는 모니터입니다.
세션들이 시간을 어디에 쓰는지를 엔진 지도 위에 그리고, 락이면 맨 앞에서 막고 있는 세션까지 따라가 보여 줍니다. 지난 순간은 재생하고, 세션 하나를 접속부터 끝까지 따라갈 수 있습니다.

버전 **0.1.0**이 첫 출시입니다. 인터넷 연결 없이 동작하며, 수집한 데이터는 사용자의 서버 밖으로 나가지 않습니다.

| 폴더 | 무엇 | 어디에 |
|---|---|---|
| [`extension/`](extension/) | 수집 확장 `pg_xray` (PostgreSQL 15~19). 설치할 수 없는 관리형 DB는 [확장 없이 쓰기](#확장-없이-쓰기-rds-같은-관리형-db) | 감시할 **DB 서버** |
| [`server/`](server/) | 모니터링 서버 `pg-xray` (패키지와 실행 파일 이름이 같음, 실행 파일 하나에 웹 화면 포함, 5대까지) | 아무 리눅스 머신(DB 서버와 같아도 됨) |

## 설치

패키지 두 개(rpm/deb)로 설치합니다. 패키지는 [릴리스 페이지](https://github.com/pg-xray/pg-xray/releases)에서 OS와 아키텍처에 맞는 것을 내려받고 `SHA256SUMS`로 확인합니다. 릴리스에 없는 조합은 아래 [패키지 만들기](#패키지-만들기)로 직접 만듭니다.

| 패키지 | 내용 |
|---|---|
| 확장 패키지 | PostgreSQL 주 버전별. `pg_xray.so`와 `.control`·`.sql` 파일 |
| 서버 패키지 `pg-xray` | `/usr/bin/pg-xray`, systemd 서비스 `pg-xray`, `/etc/pg-xray/pg-xray.env`, 데이터 `/var/lib/pg-xray` |

```bash
sudo dnf install ./pg_xray_18-0.1.0-1.el9.x86_64.rpm ./pg-xray-0.1.0-1.el9.x86_64.rpm
```

```bash
sudo systemctl enable --now pg-xray
```

설치 뒤의 설정(`shared_preload_libraries`, 모니터링 계정, 첫 관리자)은 [설치 문서](server/docs/install.md)를, 화면 읽는 법은 [화면과 판정 읽기](server/docs/guide.md)를 보세요.

## 확장 없이 쓰기 (RDS 같은 관리형 DB)

Amazon RDS·Aurora, Cloud SQL처럼 확장을 설치할 수 없는 곳에는 서버 패키지만 설치하고 `PG_DSN`으로 붙입니다. 모니터링 계정에는 `pg_monitor`만 있으면 됩니다.
서버가 확장이 없는 것을 알아채고, 확장이 모으는 지표 중 SQL로 읽을 수 있는 것(세션 상태와 대기, I/O·WAL·체크포인트·아카이브·복제 통계, `pg_stat_statements`)을 같은 주기로 직접 읽습니다.

| | 확장 있음 | 확장 없음 |
|---|---|---|
| 세션, 엔진 지도, 막는 세션 | 50ms 표본 | 0.25초마다 `pg_stat_activity` |
| 병목 판정, 장애 구간, 알림 | 됨 | 됨 |
| 계획·파싱·실행 시간, 세션별 CPU | 됨 | 없음 |
| DB 호스트의 CPU·메모리·디스크 | 됨 | 없음 (CPU 판정은 CPU 8개로 계산) |
| 실행 계획 (Pro) | 됨 | 없음 |

## 문서

| 문서 | 내용 |
|---|---|
| [설치](server/docs/install.md) | 확장과 서버 설치, 모니터링 계정, 첫 관리자, 업그레이드와 제거 |
| [화면과 판정 읽기](server/docs/guide.md) | 화면 구성, 자주 하는 일, 판정, 엔진 지도, 재생, 세션 분석, 설정, 단축키 |
| [운영](server/docs/operations.md) | 계정, 정보 보호, 알림, 여러 인스턴스, 백업, 감사 로그 |
| [문제 해결](server/docs/troubleshooting.md) | 증상별 원인과 조치, 자주 묻는 질문 |
| [확장](extension/README.md) | 수집 방식, SQL 함수, 설정, 소스에서 빌드 |

## 패키지 만들기

도커(buildx 포함)와 git만 있으면 됩니다. 확장 패키지도 함께 만듭니다. OS(el8·9·10, Debian 12·13, Ubuntu 22.04·24.04)와 아키텍처(amd64, arm64)별로 `<출력>/<아키텍처>/<OS>/`에 놓입니다.
옵션을 빼면 OS 7종 × 아키텍처 2종을 모두 만들고, 호스트와 다른 아키텍처는 에뮬레이션으로 돌아 아주 느립니다. 처음에는 하나만 만들어 보세요.

```bash
bash ./server/build.sh images --os el9 --arch amd64 --pg 15,16,17,18,19
```

```bash
bash ./server/build.sh package --out dist --os el9 --arch amd64
```

릴리스 패키지는 GitHub Actions([`.github/workflows/release.yml`](.github/workflows/release.yml))가 같은 스크립트로 만듭니다. `v<버전>` 태그를 올리면(Actions의 **tag** 작업 버튼으로도 됨) 모든 OS·아키텍처와 PostgreSQL 15~19의 패키지를 만들고 깨끗한 서버에 설치해 시험한 뒤 **초안** 릴리스에 붙이고, 관리자가 확인한 뒤 공개합니다.

자세한 옵션은 [server/packaging/README.md](server/packaging/README.md)에 있습니다.

## 테스트 부하를 걸고 모니터링하기

PostgreSQL 슈퍼유저로 접속할 수 있는 곳에서 실행하고, 그동안 화면을 봅니다.

```bash
sudo -u postgres sh ./extension/scripts/load.sh lock
```

| 시나리오 | 화면에서 확인할 것 |
|---|---|
| `lock` | 3–5초 안에 "락 대기가 병목", 막는 세션 `load-blocker` |
| `cpu` | "CPU 실행" 병목 |
| `temp` | 임시파일 I/O (디스크가 빠르면 CPU) |
| `idle` | 트랜잭션을 연 채 멈춘 세션(붉은 점) |
| `all` | 위 셋을 차례로, 타임라인에 장애 구간 세 개 |

## 라이선스

[Apache License 2.0](LICENSE). 저작권 PG X-Ray Community. 있는 그대로 제공되며 어떤 보증이나 책임도 지지 않습니다(라이선스 제7·8조).
포함된 오픈소스 구성요소의 고지는 `extension/THIRD_PARTY_NOTICES.txt`와 `server/THIRD_PARTY_NOTICES.txt`에 있습니다.

PostgreSQL은 PostgreSQL Community Association의 상표입니다. PG X-Ray는 PostgreSQL 프로젝트가 만들거나 보증한 제품이 아닙니다.
