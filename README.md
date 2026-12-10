# PG X-Ray

![PG X-Ray: pgbench와 락 시나리오가 도는 동안의 대시보드, 노드, 세션 분석](server/docs/images/demo.gif)

PostgreSQL의 DB 시간이 어디에 쓰이는지(CPU, I/O, 락, WAL 등) 보고 지금의 병목을 판정하는 모니터입니다.
세션들이 시간을 어디에 쓰는지를 엔진 지도 위에 그리고, 락이면 맨 앞에서 막고 있는 세션까지 따라가 보여 줍니다. 지난 순간은 재생하고, 세션 하나를 접속부터 끝까지 따라갈 수 있습니다.

버전 **0.1.0**이 첫 출시입니다. 인터넷 연결 없이 동작하며, 수집한 데이터는 사용자의 서버 밖으로 나가지 않습니다.

| 폴더 | 무엇 | 어디에 |
|---|---|---|
| [`extension/`](extension/) | 수집 확장 `pg_xray` (PostgreSQL 16·18, 15·17·19는 빌드만 확인) | 감시할 **DB 서버** |
| [`server/`](server/) | 모니터링 서버 `pg-xray` (패키지와 실행 파일 이름이 같음, 실행 파일 하나에 웹 화면 포함, 5대까지) | 아무 리눅스 머신(DB 서버와 같아도 됨) |

## 설치

패키지 두 개(rpm/deb)로 설치합니다. 패키지는 릴리스 페이지에서 내려받거나 아래처럼 직접 만듭니다.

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

```bash
bash ./server/build.sh images
```

```bash
bash ./server/build.sh package --out dist --os el9
```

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
