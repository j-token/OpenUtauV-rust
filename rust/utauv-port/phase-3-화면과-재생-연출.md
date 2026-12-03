# P3 화면과 재생 연출

## 목표

피아노 롤 보기 메뉴, 재생 연출, 테마, 외형 설정, 설정 창, 트랙 헤더가 UtauV와 같게 보이고 동작한다.

## 의존

- 선행: P2 (P1의 설정 필드를 씀)
- 기준 C#: `OpenUtau/Controls/PianoRoll.axaml(.cs)`, `NotesCanvas.cs`, `PhonemeCanvas.cs`, `TrackHeader.axaml(.cs)`, `ViewModels/NotesViewModel.cs`, `PreferencesViewModel.cs`, `TrackHeaderViewModel.cs`, `Colors/*.axaml`, `ThemeManager.cs`, `Views/PreferencesDialog.axaml`
- 후행: P7(영상 내보내기, 립싱크), P8

## 보기 메뉴 (C# `PianoRoll.axaml:298-416`)

```text
보기
├ 가수 스탠딩 표시 / 가수 아이콘 표시 / 다른 트랙 노트 표시      (Rust에 있음)
├ Playback Effects ▶                                            (새로 만듦)
│   ├ Center Playback Note Vertically     ShowPlaybackVerticalFollow
│   ├ Highlight Notes On Playback         ShowPlaybackNoteHighlight (Rust는 설정 창에만 있음)
│   ├ Bounce Notes On Playback            ShowPlaybackNoteBounce   (Rust는 설정 창에만 있음)
│   ├ Orbit Notes On Playback             ShowPlaybackNoteOrbit
│   ├ Spin Portrait With Notes            ShowPlaybackPortraitSpin
│   └ Rainbow Notes, Phonemes and Keyboard ShowRainbowEffect
├ 트랙 색상 UI 사용 / Full Screen / 음계 표시 / 일시정지할 때 / 자동 스크롤  (Rust에 있음)
└ Piano Roll ▶
    ├ Detach                              (Rust는 최상위 항목, 하위 메뉴로 옮김)
    ├ Hide                                (새로 만듦)
    └ TikTok recording mode               (새로 만듦, 스크린샷의 "Video Mode")
```

## 기능 목록

| 묶음 | 기능 | Rust 현황 | 규모 |
|---|---|---|---|
| 재생 연출 | 하이라이트 페이드 속도 설정 | 있음(`views/playback_note.rs`, 속도는 상수) | S |
| 재생 연출 | 바운스 높이·길이 설정 | 있음(상수) | S |
| 재생 연출 | 세로 따라가기(여백, 감쇠, 최대 이동) | 없음 | M |
| 재생 연출 | 궤도(템포 비례) | 없음 | M |
| 재생 연출 | 가수 스탠딩 회전 | 없음 | S |
| 재생 연출 | 무지개(노트·음소·건반, 가수 테마보다 우선) | 없음 | M |
| 피아노 롤 | 숨기기, TikTok 녹화 레이아웃 | 없음 | M |
| 피아노 롤 | 파형의 프레이즈 경계 점선 | 없음 | S |
| 피아노 롤 | 피치 편집 모드에서 다른 노트 어둡게(PitchEditDim) | 일부 | S |
| 피아노 롤 | 배경 이미지와 불투명도 | 없음 | S |
| 피아노 롤 | 음소 패널(ShowPhonemePanel), DiffSinger 막대 표시 | 일부 | M |
| 외형 | 내장 테마 8종(DarkNew, Graphite, Ice, LightBreeze, Neapolitan, Silver, SynthV, Teal) | 없음(Light·Dark만) | M |
| 외형 | 가수별 테마와 편집 창 | 없음 | M |
| 외형 | 테마 편집기 쉬운/고급 모드, 이미지에서 팔레트 뽑기 | 일부 | M |
| 외형 | 노트·버튼·UI 모서리, 노트 불투명도, 하이라이트 두께, 트랙 색 불투명도, 노트 글꼴 | 없음 | S |
| 설정 창 | 섹션 재구성, 슬라이더 값 직접 입력, 기본값 되돌리기 | 일부 | M-L |
| 트랙 헤더 | 버튼 배치, 렌더 상태 표시, 배경색 | 일부 | M |
| 성능 | 저사양 모드, 재생 화면 갱신 주기(30~모니터 주사율) | 없음 | S |
| 시작 | 스플래시, 환영 대화상자(언어·경로·테마) | 일부 | S |

## 재생 연출 구조

```mermaid
classDiagram
    class PlaybackEffects {
        +틱(현재_틱, 경과_초)
        +노트_장식(노트) NoteDecoration
        +스크롤_목표() Option~세로위치~
    }
    class Highlight
    class Bounce
    class Orbit
    class PortraitSpin
    class Rainbow
    class VerticalFollow
    PlaybackEffects *-- Highlight
    PlaybackEffects *-- Bounce
    PlaybackEffects *-- Orbit
    PlaybackEffects *-- PortraitSpin
    PlaybackEffects *-- Rainbow
    PlaybackEffects *-- VerticalFollow
```

기존 `playback_note.rs`의 하이라이트와 바운스를 이 구조로 옮기고, 나머지 넷을 더한다. 모든 효과는 설정이 꺼져 있거나 저사양 모드이면 아무 일도 하지 않는다.

```text
세로따라가기.틱(재생_노트, 화면, 경과_초):
    재생_노트가 없으면 반환 없음
    목표 = 재생_노트의 음높이를 화면 세로 가운데에 두는 위치
    거리 = 목표 - 화면.현재_세로위치
    만약 |거리| < 여백(PlaybackVerticalFollowMargin 반음): 반환 없음
    이동 = 거리 × (1 - e^(-감쇠 × 경과_초))
    이동을 ±최대이동(PlaybackVerticalFollowMaxStep 반음)으로 자름
    반환 화면.현재_세로위치 + 이동
```

정확한 식과 단위는 C# `PianoRoll.axaml.cs:379` 근처와 `NotesViewModel`에서 확인해 맞춘다.

## 테마

```text
팔레트.이름으로(이름):
    "Light", "Dark" → 기존 팔레트
    UtauV 내장 테마 이름 → Colors/<이름>.axaml에서 옮긴 팔레트 상수
    그 밖 → 사용자 테마 파일, 없으면 기본값
가수_테마가_켜져_있고 현재 가수에 테마가 있으면 그 색을 위에 덮음
무지개가 켜져 있으면 가수 테마보다 우선
```

C# axaml 브러시 키를 Rust `Palette` 필드로 옮기는 대응표는 이 단계에서 `rust/utauv-port/theme-keys.md`로 따로 만든다.

## 구현 순서

1. 보기 메뉴 구조를 바꾸고, 이미 있는 하이라이트·바운스를 메뉴에 연결한다.
2. `PlaybackEffects` 틀을 만들고 세로 따라가기, 회전, 궤도, 무지개 순서로 더한다.
3. 외형 설정(모서리, 불투명도, 글꼴, 배경 이미지)을 그리기 코드에 연결한다.
4. 내장 테마 8종과 가수별 테마를 옮긴다.
5. 설정 창을 C# 섹션 순서대로 재구성한다.
6. 피아노 롤 숨기기와 TikTok 녹화 레이아웃을 만든다.
7. 트랙 헤더, 저사양 모드, 갱신 주기를 맞춘다.

## 최소 검증

- 재생 효과마다 켰을 때와 껐을 때 스크린샷을 UtauV와 나란히 남긴다.
- 세로 따라가기 단위 테스트: 여백 안에서는 움직이지 않고, 한 틱 이동량이 최대 이동을 넘지 않는다.
- 테마 9종을 바꿔 가며 주 창, 피아노 롤, 설정 창 스크린샷을 남긴다.
- 저사양 모드에서 재생 중 CPU 사용률이 꺼진 상태보다 낮다(수치를 기록).

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-08 | 무지개, 궤도, 회전을 매 프레임 다시 그리면 GPUI에서 재생이 끊길 수 있다. Rust 재생 효과는 지금 30fps 고정 틱이다 | 갱신 주기 설정을 먼저 만들고 효과는 그 주기를 따름 | 긴 프로젝트를 재생하며 프레임 시간을 측정해, 66Hz에서 16ms 안에 그리는지 확인 |

## 종료 조건

보기 메뉴 항목이 모두 동작하고, 위 비교 스크린샷에서 UtauV와 눈에 띄는 차이가 없다.

## 진행

### 한 것

- 테마: `ThemeManager.builtInThemes` 10종(Light, Dark, Dark_New, SynthV, Light Breeze, Neapolitan, Dark Teal, Graphite, Ice, Silver)을 `theme.rs`에 옮겼다. 기본값은 Graphite이고, Midnight→Dark_New, Daylight→Light 별칭을 따른다. 내장 테마는 편집할 수 없다. 트랙 색은 29종이다.
- 외형:
  - 버튼과 UI 모서리(`SetUiCornerRadii`)를 대화상자 버튼과 콤보에 적용했다.
  - 노트 모서리, 불투명도, 하이라이트 두께는 `NotesCanvas.RenderNoteBody`를 따른다. 트랙 색, 하이라이트 혼합, 무지개, 불투명도 순서로 칠한다.
  - 고스트 노트 설정을 지킨다. 전에는 항상 그렸다.
  - 파트 배경은 트랙 색과 트랙 색 불투명도를 쓴다.
  - 피아노 롤 배경 이미지를 `UniformToFill`로, 초상화 아래에 그린다.
- 재생 연출:
  - 하이라이트 페이드와 바운스는 설정값을 쓴다.
  - 노트 궤도(`RofloficEffects.OrbitOffset/OrbitRotation`)를 넣었다. 템포에 비례한다.
  - 무지개는 노트, 건반, 음소, 재생선에 적용한다. 33 ms 주기다.
  - 세로 따라가기(`MaybeAutoScrollVertical`)를 넣었다.
  - 저사양 모드에서는 하이라이트, 바운스, 궤도, 무지개, 고스트 노트, 호버 글로를 끈다.
  - 재생 위치 갱신 주기는 `PlaybackUpdateRate`(30–360 Hz)를 따른다.
- 보기 메뉴: 재생 효과 하위 메뉴에 체크 6개를 두었다. 피아노 롤 하위 메뉴에는 분리 체크와 숨기기가 있다. 숨기기는 별도 창을 닫는다.
- 설정 창은 `PreferencesDialog.axaml` 순서로 다시 짰다.
  - 재생: 페이드, 바운스, 세로 따라가기 슬라이더.
  - 외형: 일반, 테마, 글꼴, 노트, 트랙 색, 피아노 롤 그룹.
  - UTAU: 끝 음소 늘리기, 교차 피치 블렌드.
  - DiffSinger: 테이크 잠금, 부분 리테이크, 자동 SP와 ms, 렌더 구간 경계.
  - 고급: 자동 저장 방식과 간격, ffmpeg 경로와 찾기.
  - `NumberSlider`는 오른쪽 클릭으로 `Default`로 돌아간다. 값 상자에 직접 입력할 수 있다(Enter·다른 곳 클릭으로 확정, 범위로 자름, Escape는 취소).
- 트랙 헤더 메뉴: UtauV의 "설정 맞추기"와 "선택 트랙 가수 돌리기"를 음색 재매핑 뒤에 더했다([P4 진행](phase-4-편집-기능.md#진행-2026-12-03)).

### 미룬 것

| 항목 | 이유 |
|---|---|
| 초상화 회전 | GPUI 0.2.2 `img`에 회전 변환이 없다. 메뉴 체크와 설정은 저장한다 |
| 궤도 중인 무지개 노트의 그라디언트 | 회전한 노트는 다각형으로 그리는데, 다각형은 단색만 칠할 수 있다 |
| TikTok 녹화 레이아웃 | 주 창 레이아웃 변경이 필요하다 |
| 트랙 헤더(UtauV 변경분) 나머지 | 렌더러 표시(`SINE`)와 메뉴의 일괄 변경 두 항목만 맞췄다. 가수 메뉴의 검색·팀 하위 메뉴·"선택한 N개 트랙에 적용"·"Select singer ..."는 Rust가 가수 플라이아웃을 쓰고 가수 선택 대화상자가 아직 없어 함께 미뤘다 |
| 가수별 테마(`CustomSingerTheme`)와 관리 창 | 편집기가 없다. 토글은 저장하고, 관리 버튼은 비활성이다 |
| 노트 글꼴, 노트에 UI 글꼴 쓰기, 사용자 UI 글꼴 | 설정만 저장한다. 그리기 쪽 글꼴 교체는 아직 없다 |
| 가수 플라이아웃, DiffSinger 바 스타일, 피치 편집 모드·흐림, 파형 구간 경계, 창 렌더 백엔드 | 설정 창 항목만 있다. 동작은 P4 이후 해당 기능과 함께 붙인다. 립싱크 설정은 P7에서 피아노 롤에 연결했다([P7 진행](phase-7-외부-엔진-형식-내보내기.md#앱-연결립싱크영상)) |
| 사용자 테마 가져오기 버튼, Wine 경로(비 Windows) | 아직 옮기지 않았다 |
| 텍스트 상자에 UI 모서리 적용 | 콤보와 버튼만 적용했다 |
| `theme-keys.md` 대응표 | 이번 단계에서 만들지 않았다 |
| 재생 효과 타이머 | 하이라이트와 무지개는 아직 30/33 ms 고정 틱이다. 갱신 주기 설정은 재생 위치 틱에만 적용된다 |
