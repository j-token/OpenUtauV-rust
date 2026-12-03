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
