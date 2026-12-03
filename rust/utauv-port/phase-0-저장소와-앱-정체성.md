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

1. UtauV 원본 워크플로가 이 저장소에서 저절로 돌지 않게 한다. **완료.** `discord-commit-notifications.yml`은 GitHub에서 비활성화했다. 예약 실행이 있던 `build.yml`, `release-cleanup.yml`, `stale.yml`은 등록 전이라 끌 수 없어서 `schedule:`을 지우고 수동 실행만 남겼다(`utauv` 병합 때 이 세 곳은 다시 지운다). 나머지(`release-to-utauv-repo.yml`, `auto-merge.yml`)는 수동 실행이나 PR 이벤트에서만 돈다.
2. 앱 이름과 주소를 `rust/crates/openutau/src/app_info.rs`에 모은다. **완료.** 창 제목 `UtauV v…`, 도움말·이슈·업데이터 링크는 emeraldsingers/UtauV. DAW 연동 경로(`%TEMP%\OpenUtau\PluginServers`)와 User-Agent는 UtauV C#도 `OpenUtau`를 쓰므로 그대로 둔다.
3. exe 이름을 UtauV C#과 같은 `UtauV.exe`로 바꾼다. **완료.** 바이너리 crate 이름이 바뀌어도 앱 로그가 남도록 `logging::is_app_target`이 자기 crate 이름도 받는다.
4. `UtauV-rust.nsi`를 만든다. **완료.** 설치 폴더 `UtauV-Rust`, 제거 키 `UtauV-Rust`, 바로가기 "UtauV (Rust)".
5. `rust-windows.yml`의 산출물 이름과 릴리스 본문을 UtauV에 맞춘다. **완료.**
6. 병합으로 바뀐 UtauV 자산 때문에 깨진 곳을 고친다. **완료.** UtauV `Strings.axaml`에 없는 원본 OpenUtau 기능 문자열 6개는 `i18n::PORT_ONLY_STRINGS`로 보충했다. 업데이터 아이콘 테스트 기대값을 UtauV 아이콘(가장 큰 PNG 256px)에 맞췄다.

아이콘·로고는 병합으로 `OpenUtau/Assets/`가 UtauV 자산이 되면서 이미 UtauV 것이 쓰인다(B-07).

## 최소 검증

- `cargo build --release -p openutau`로 만든 exe의 창 제목이 "UtauV"로 시작한다.
- `makensis`로 만든 설치 프로그램을 OpenUtau(Rust)가 이미 설치된 PC에 설치하면 두 앱의 바로가기와 제거 항목이 모두 남는다.
- `gh workflow list -a`에서 UtauV 원본 워크플로 6개가 `disabled_manually` 상태다.

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-07 | UtauV 이름·아이콘·로고를 이 포팅에 써도 되는지. 코드는 MIT지만 로고와 캐릭터 그림은 따로 권리가 있을 수 있다 | 병합된 UtauV 자산(`OpenUtau/Assets/`)을 그대로 씀. 공개 릴리스 전에 결정 | UtauV 쪽 허락을 받거나, 사용자가 쓸 아이콘을 정함 |

## 종료 조건

설치 프로그램과 포터블 zip이 UtauV 이름으로 만들어지고, 위 최소 검증 세 가지를 통과한다.
