# P4 편집 기능

## 목표

UtauV의 편집 기능(AutoPitch, 하모니 생성, 비브라토 변형, 일괄 편집, 가수 선택)이 Rust판에서 같은 결과를 낸다.

## 의존

- 선행: P2 (비브라토 변형 필드, SimplexNoise)
- 기준 C#: `OpenUtau.Core/Editing/AutoPitchEdit.cs`(1671줄), `AutoPitchLegacyEdit.cs`, `HarmGenEdit.cs`(1377줄), `NoteBatchEdits.cs`, `LyricBatchEdits.cs`, `Ustx/UNote.cs`(UVibrato), `SingerManager.cs`, `Util/VoicebankFingerprint.cs`, `OpenUtau/Views/HarmGenDialog`, `SingerSelectorDialog`, `ViewModels/TracksViewModel.cs`
- 후행: P8

## 기능 목록

| 기능 | 설명 | Rust 현황 | 규모 |
|---|---|---|---|
| AutoPitch | 노트에서 자연스러운 피치 곡선을 자동 생성. 레거시 방식 포함 | 없음 | L |
| 하모니 생성 | 선택 노트로 화음 파트 생성, 4성부 제한 없음, 음역 지정 | 없음 | L |
| 비브라토 변형 | 노이즈로 비브라토 모양·깊이를 흔듦 | 없음(필드는 P2) | M |
| 노트·가사 일괄 편집 추가분 | C# `NoteBatchEdits`(+606줄), `LyricBatchEdits`(+59줄) | 일부 | M |
| 프레이즈 다시 만들기 (Ctrl+Shift+R) | 선택 노트의 프레이즈 캐시를 비우고 다시 렌더 | 없음 | S |
| 여러 트랙 일괄 변경 | 가수, 음소기, 조옮김을 여러 트랙에 한 번에 | 미확인 | S-M |
| 가수 선택 대화상자 | 엔진별 묶음, 즐겨찾기, 검색 | 일부(플라이아웃만) | M |
| 가수 팀 표시 | 보이스뱅크 설정 `Team` 필드 | 없음 | S |
| 가수 교체 제안 | 지문(fingerprint)으로 같은 음원의 새 버전을 찾음 | 없음 | M |
| 노트 속성 슬라이더 직접 입력 | NumberSlider | 미확인 | S |

## 구성

```mermaid
flowchart LR
    UI[피아노 롤 메뉴·대화상자] --> EDIT[openutau-doc editing]
    EDIT --> AP[auto_pitch.rs]
    EDIT --> HG[harm_gen.rs]
    EDIT --> NB[note_edits.rs 추가분]
    AP --> CMD[명령: 피치 점·곡선 변경]
    HG --> CMD2[명령: 새 파트 추가]
    NB --> CMD3[명령: 노트 변경]
    CMD & CMD2 & CMD3 --> UNDO[실행 취소 묶음 하나]
```

모든 편집은 기존 `openutau-doc` 명령으로 표현하고, 한 번 실행이 실행 취소 한 번으로 되돌아가게 묶는다.

## 의사코드

```text
하모니생성.실행(파트, 선택_노트, 설정):
    선택_노트가 없으면 중단
    설정.음역이 잘못되면 거부("음역을 읽을 수 없습니다")
    새_노트들 = 빈 목록
    선택_노트 각각에 대해:
        화음_음들 = 설정의 화성 규칙으로 노트 위·아래 음 계산
        음역 밖이면 옥타브를 옮겨 음역 안으로, 그래도 밖이면 버림
        새_노트들에 추가 (가사·길이는 원래 노트에서 복사)
    새_노트들이 비면 거부("만들 노트가 없습니다")
    실행취소_묶음 시작
        설정.대상이 새 트랙이면 트랙 추가
        새 파트에 새_노트들 추가
    실행취소_묶음 끝
```

```text
비브라토.오프셋(시각, 비브라토):
    기본 = 기존 비브라토 사인 곡선
    만약 variation = 0: 반환 기본
    노이즈 = SimplexNoise(seed=variation_seed).값(시각 × variation_freq)
    깊이_배율 = 1 + variation × 노이즈
    피치_흔들림 = pitch_variation × 노이즈
    반환 기본 × 깊이_배율 + 피치_흔들림
```

비브라토 식은 C# `UNote.cs:309-341`의 실제 식으로 바꿔 적용한다. 위 식은 구조만 보인다.

AutoPitch는 C#이 1600줄이 넘으므로, 옮기기 전에 C# 코드를 읽고 단계별 의사코드를 이 문서에 먼저 더한다.

## 구현 순서

1. 비브라토 변형을 렌더 피치 계산에 연결한다(데이터는 P2에 있음).
2. 프레이즈 다시 만들기 명령과 단축키를 넣는다.
3. 노트·가사 일괄 편집 추가분을 대조해 옮긴다.
4. 하모니 생성과 그 대화상자를 만든다.
5. AutoPitch를 옮긴다.
6. 가수 선택 대화상자, 팀 표시, 지문·교체 제안을 만든다.
7. 여러 트랙 일괄 변경과 슬라이더 직접 입력을 맞춘다.

## 최소 검증

- 하모니 생성과 AutoPitch: C# 테스트(`HarmGenTest.cs`)의 입력과 기대값을 Rust 테스트로 옮겨 같은 결과를 낸다. AutoPitch는 C#에서 같은 입력으로 뽑은 피치 점을 기대값으로 쓴다.
- 비브라토 변형: 같은 시드에서 C#과 피치 곡선 샘플 20개가 오차 0.01 반음 안에서 같다.
- 각 편집을 실행한 뒤 실행 취소 한 번으로 원래 프로젝트와 같아진다.

## 막힌 점

이 단계에만 해당하는 막힌 점은 없다. C#과 결과를 대조하려면 C#판을 빌드하거나 UtauV 릴리스를 실행할 수 있어야 한다(→ [P8](phase-8-검증과-출시.md)).

## 종료 조건

위 검증이 통과하고, 기능 목록의 모든 항목이 피아노 롤 메뉴에서 실행된다.

## 진행 (2026-12-03)

### 한 것

- 비브라토 변형
  - `util/simplex_noise.rs`: C# `SimplexNoise`와 .NET 시드 `Random`(`NextBytes`, `Next`)을 옮겼다. 시드 5개, 위치 6개의 값을 C#에서 뽑아 테스트한다.
  - `UVibrato.Evaluate`·`EvaluateVolume`의 변형 식(위상 흔들림 0.33, 피치 흔들림 ×100, 깊이 정규화)을 옮겼다. 20개 위치의 피치·볼륨이 C#과 1e-5 안에서 같다.
  - `VibratoPreset`의 변형 필드 4개, 기본 프리셋, 노트 속성 패널의 변형·피치 변형·주파수 슬라이더와 시드 상자, "New Seed" 버튼, 노트 기본값 대화상자 적용분을 넣었다.
  - 렌더는 바꾸지 않았다. UtauV 렌더(`PhraseSource.cs`의 `VibratoSource`, 커밋 17bf25e7)는 변형 값을 쓰지 않는다. 변형은 피아노 롤 곡선에만 보인다.
- 노트 일괄 편집 추가분: `RandomPitchDeviation`(크기·주파수 대화상자 두 개), `BakePointsToPITD`(되돌리기용 전용 명령), `SimplifyPitchPoints`(Douglas–Peucker, ε 2), 메뉴 순서는 UtauV를 따른다. `AddPhoneticHints`는 UtauV처럼 음소 결과에서 힌트를 만든다.
- 프레이즈 다시 만들기: `DiffSingerRetakeCommand`, 노트 메뉴 항목(트랙 렌더러가 DiffSinger일 때), Ctrl+Shift+R. 프레이즈 캐시 삭제 → 믹스 비우기 → 노트 retake +1 순서다. C#은 프레이즈 비교에서 파트 위치를 두 번 더해 위치 0인 파트에서만 맞으므로, Rust는 `LoadRenderedPitch`와 같은 비교를 쓴다.
- 다시 뽑기(`RerollPreservingLocks`): 노트 메뉴 마지막 항목(DiffSinger 파트이고 테이크 잠금이 켜졌을 때). `take_reroll::request` 후 파트 사전 렌더를 알린다.
- 보존 구간 브러시: 툴바 잠금 토글(DiffSinger 파트에서만 보임), 왼쪽 드래그는 칠하고 오른쪽 드래그는 지운다. 놓을 때 `SetPreservedRangesCommand` 하나로 묶고, 바뀌는 것이 없으면 명령을 만들지 않는다. 보존 구간과 드래그 미리보기를 노트 아래에 그린다.
- 트랙 헤더 렌더러 표시: 가수가 없거나 불러오지 못했으면 설정과 상관없이 `SINE`(C# `SineRenderer.IsFallbackActive`).

### 미룬 것

| 항목 | 이유 |
|---|---|
| 하모니 생성(HarmGenEdit 1377줄, 대화상자) | 조성 추정·화음 창·스타일 프로필·성부 배치까지 한 덩어리라 이번 작업 시간 안에 C# 테스트와 맞출 수 없었다 |
| AutoPitch(1671줄)·AutoPitchLegacy, Ctrl+E·Ctrl+T, 초기화 메뉴의 AutoPitchUnload | 위 문서 규칙대로 단계별 의사코드를 먼저 써야 하는 크기라 이번에 하지 않았다 |
| 가수 선택 대화상자, 팀 표시, 지문 교체 제안 | 위 두 항목 뒤 순서라 손대지 못했다. P7 앱 연결 작업에서 다시 봤지만 미뤘다: `SingerSelectorDialog`는 1080×680 창에 엔진 콤보, 검색 상자, 즐겨찾기 토글, 6열 카드 격자, 스탠딩·정보 패널까지 있는 L 규모다. C#은 이 대화상자와 팀(`USinger.Team`) 하위 메뉴를 트랙 헤더의 가수 메뉴(`TrackHeaderViewModel` 463-550행)에서 여는데, Rust는 그 메뉴 없이 가수 플라이아웃만 쓴다. 팀 값은 `openutau-classic`의 `VoicebankConfig`에서 읽어야 하는데 그 crate는 이번 작업 범위 밖이다 |
| 여러 트랙 일괄 변경, `NumberSlider` 직접 입력 | 같은 이유. P7 앱 연결 작업에서도 SVP 대화상자·립싱크·외부 엔진 연결을 먼저 하느라 하지 않았다 |
| retake가 실제로 다른 결과를 내는 것 | C#은 `DiffSingerUtils.RetakeHash`를 분산 캐시 키에 넣는다. Rust `openutau-diffsinger`에는 아직 없어서, 지금은 캐시 파일 삭제와 믹스 비우기만 효과가 있다. 그 크레이트는 다른 작업 범위다 |