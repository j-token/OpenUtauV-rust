# P0 저장소와 앱 정체성

## 목표

이 저장소에서 빌드한 앱이 "UtauV (Rust)"라는 이름으로 설치되고 릴리스된다. 원본 OpenUtau(Rust)와 같은 PC에 나란히 설치해도 서로 덮어쓰지 않는다.

## 의존

- 선행: 없음
- 외부 입력: UtauV의 이름, 아이콘, 로고 자산(`OpenUtau/Assets`, `Logo/`)과 그 사용 조건(B-07)
- 후행: P1(데이터 폴더 이름이 앱 이름을 따른다), P8(릴리스)

## 구현 트리

```text
.github/workflows/
  rust-windows.yml           산출물 이름 UtauV-rust-*, 릴리스 제목, 태그 접두사 rust-v
  (UtauV 원본 워크플로)      GitHub에서 비활성화만 하고 파일은 남김
rust/installer/
  UtauV-rust.nsi             OpenUtau-rust.nsi를 바탕으로 새로 만듦: 설치 폴더, 제거 키, 바로가기 이름
rust/crates/openutau/
  build.rs / 리소스          exe 아이콘과 버전 정보
  src/app_info.rs (또는 기존 위치)  앱 표시 이름, 업데이터가 볼 저장소
rust/Cargo.toml              [workspace.package] version을 UtauV 포팅용 번호로 시작
```

## 이름이 쓰이는 곳

```mermaid
flowchart LR
    NAME[앱 이름 상수 하나] --> TITLE[창 제목]
    NAME --> NSI[설치 프로그램]
    NAME --> REL[릴리스 산출물 이름]
    NAME --> DATA[데이터 폴더 이름 → P1]
    NAME --> UPD[업데이터 저장소]
```

## 구현 순서

1. UtauV 원본 워크플로를 비활성화한다: `build.yml`, `release-cleanup.yml`, `discord-commit-notifications.yml`, `release-to-utauv-repo.yml`, `auto-merge.yml`, `stale.yml`. 파일을 지우지 않는 것은 `utauv` 병합 때 충돌을 피하기 위해서다. GitHub는 워크플로를 처음 실행될 때 등록하므로, 등록 전에는 비활성화할 수 없다. 2026-12-03에 `discord-commit-notifications.yml`만 등록되어 비활성화했다. 나머지는 등록되는 대로 같은 처리를 하고, `gh api repos/j-token/OpenUtauV-rust/actions/workflows`로 상태를 확인한다. `rust/docs`는 루트 `.gitignore`의 `docs/` 규칙에 걸리므로 이 로드맵은 `rust/utauv-port/`에 둔다.
2. 창 제목, 정보 대화상자, 업데이터에 흩어진 앱 이름과 저장소 주소를 상수 하나로 모은다.
3. `UtauV-rust.nsi`를 만든다. 원본과 겹치지 않게 설치 폴더 `UtauV-Rust`, 제거 키, 바로가기 이름을 정한다.
4. 아이콘을 UtauV 것으로 바꾼다(B-07이 풀린 뒤).
5. `rust-windows.yml`의 산출물 이름과 릴리스 본문을 UtauV에 맞춘다.

## 최소 검증

- `cargo build --release -p openutau`로 만든 exe의 창 제목이 "UtauV"로 시작한다.
- `makensis`로 만든 설치 프로그램을 OpenUtau(Rust)가 이미 설치된 PC에 설치하면 두 앱의 바로가기와 제거 항목이 모두 남는다.
- `gh workflow list -a`에서 UtauV 원본 워크플로 6개가 `disabled_manually` 상태다.

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-07 | UtauV 이름·아이콘·로고를 이 포팅에 써도 되는지. 코드는 MIT지만 로고와 캐릭터 그림은 따로 권리가 있을 수 있다 | 이름만 "UtauV (Rust)"로 쓰고 아이콘은 기존 OpenUtau 아이콘을 유지 | UtauV 쪽 허락을 받거나, 사용자가 쓸 아이콘을 정함 |

## 종료 조건

설치 프로그램과 포터블 zip이 UtauV 이름으로 만들어지고, 위 최소 검증 세 가지를 통과한다.
