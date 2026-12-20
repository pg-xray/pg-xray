# PG X-Ray 사용자 문서

PG X-Ray는 PostgreSQL의 **DB 시간이 어디에 쓰이는지**를 실시간으로 보여 주는 병목 모니터입니다.
락, I/O, CPU, WAL, 복제 중 무엇이 지금 서버를 느리게 하는지 판정하고, 락이면 막고 있는 세션까지 찾습니다.

| 문서 | 내용 |
|---|---|
| [설치](install.md) | 요구 사항, 확장·서버 패키지 설치(rpm/deb), 첫 계정, HTTPS, 업그레이드 |
| [화면과 판정 읽기](guide.md) | 화면 구성, 자주 하는 일, 판정, 엔진 지도, 재생, 세션 분석, 상태 점검, 데이터베이스, 설정, 단축키 |
| [운영](operations.md) | 계정, 정보 보호, 알림, 여러 인스턴스, 백업, 감사 로그 |
| [문제 해결](troubleshooting.md) | 자주 겪는 문제와 FAQ |

## 기록과 감시 대수

- 서버는 감시하는 인스턴스마다 최근 기록을 메모리에 둡니다. 기본 5분이고, **설정 › 수집**에서 분(`XRAY_MEMORY_MINUTES`, 최대 180) 또는 크기(`XRAY_MEMORY_MB`)로 늘립니다. 화면의 타임라인, 재생, 세션 분석은 이 기록 안에서 움직입니다.
- 기록은 디스크에 저장하지 않으며, 서버를 재시작하면 다시 쌓입니다.
- 인스턴스는 5대까지 감시합니다.

## 지원 버전

- PostgreSQL **15~19** (확장 `pg_xray`, 버전마다 따로 빌드한 배포본. 버전별 차이는 [문제 해결 › PostgreSQL 버전](troubleshooting.md#postgresql-버전)). 확장을 설치할 수 없는 관리형 DB는 확장 없이 붙습니다([README](../../README.md#확장-없이-쓰기-rds-같은-관리형-db)).
- 서버: Linux x86_64 / arm64 (배포본은 glibc 2.31 이상). 웹 화면은 최신 Chrome, Edge, Firefox, Safari.

## 라이선스

- PG X-Ray 서버와 확장은 [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)입니다(배포물의 `LICENSE`, `NOTICE`). 있는 그대로 제공되며 어떤 보증이나 책임도 지지 않습니다.
- 포함된 오픈소스의 저작권 고지와 라이선스 전문: `THIRD_PARTY_NOTICES.txt`
