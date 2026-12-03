# P1 설정·데이터 폴더 호환

## 목표

UtauV를 쓰던 사용자가 Rust판을 처음 실행하면 UtauV의 설정, 가수, 리샘플러, 템플릿이 그대로 보인다. Rust판은 UtauV의 설정 파일에 쓰지 않는다: 처음 실행할 때 `prefs.json`·`note-defaults.json`을 같은 폴더의 `prefs-rust.json`·`note-defaults-rust.json`으로 복사하고 이후에는 복사본만 읽고 쓴다(사용자 결정, 2026-12-03). 가수 등 데이터 폴더는 함께 쓴다.

## 의존

- 선행: P0(앱 이름)
- 기준 C#: `OpenUtau.Core/Util/PathManager.cs`, `Preferences.cs`, `LegacyDataMigration.cs`, `NotePresets.cs`
- 후행: P2 이후 모든 단계가 여기서 정한 경로와 설정 구조를 쓴다

## UtauV 폴더 규칙 (확인한 사실)

| 실행 형태 | 데이터 폴더(가수·캐시 등) | prefs.json·note-defaults.json |
|---|---|---|
| Windows 설치판 (`installed.txt`가 exe 폴더나 RootPath에 있음) | `문서\UtauV\Data` | `문서\UtauV\` |
| Windows 포터블, exe가 `bin` 폴더 안 | `RootPath\Data` (RootPath = `bin`의 상위 폴더) | `RootPath\` |
| Windows 포터블, exe가 바로 있음 | exe 폴더 | exe 폴더 |
| macOS | `~/Library/UtauV`, 캐시는 `~/Library/Caches/UtauV` | 데이터 폴더와 같음 |
| Linux AppImage | `$XDG_DATA_HOME/UtauV` | 데이터 폴더와 같음 |
| Linux 압축판 | `RootPath/Data` | `RootPath/` |

노트 기본값 파일은 `note-defaults.json`이다. 원본의 `notepresets.json`은 데이터 폴더에 있으면 레거시로 읽는다.

## 구현 트리

```text
openutau-core/src/util/
  path_manager.rs
    PathManager           root_path, binary_path, data_path, cache_path, prefs_dir 추가
    detect_platform()     위 표 그대로
    legacy_data_sources   bin 사슬 경로 (캐시 정리에 씀)
    cache_paths()         현재 캐시 + 레거시 캐시
    resamplers_paths()    기본 + additional_resampler_path
    singer_themes_path()
  preferences.rs
    SerializablePreferences  UtauV 필드 53개 추가, default_snap_curve 제거
    extra: Map<String, Value>  모르는 필드 보존 (#[serde(flatten)])
    write_to()            .tmp에 쓴 뒤 교체
    shipped_defaults()    RootPath의 prefs-default.json을 먼저 찾음
    migrate()             DefaultRenderer "Classic", Theme, PreferPortAudio 마이그레이션 뒤 저장
  legacy_data_migration.rs (새 파일)
    is_needed(), run(진행률 콜백)
openutau/src/views/dialogs/
  legacy_data_migration.rs  진행률 대화상자 (C# LegacyDataMigrationDialog)
```

`SerializablePreferences`에 더할 필드는 [Core 조사의 2절 표](#preferences-추가-필드)를 따른다.

## 경로 결정

```mermaid
flowchart TD
    S[시작] --> OS{운영체제}
    OS -->|macOS| MAC[~/Library/UtauV]
    OS -->|Linux| APP{APPIMAGE 환경변수}
    APP -->|있음| XDG[XDG_DATA_HOME/UtauV]
    APP -->|없음| LROOT[RootPath/Data]
    OS -->|Windows| INST{installed.txt}
    INST -->|있음| DOC[문서/UtauV/Data<br/>prefs는 문서/UtauV]
    INST -->|없음| PKG{exe가 bin 안}
    PKG -->|예| WROOT[RootPath/Data<br/>prefs는 RootPath]
    PKG -->|아니오| EXE[exe 폴더]
```

```text
PathManager.감지():
    exe_폴더 = 현재_실행파일의_폴더
    루트 = exe_폴더
    bin_사슬 = 빈 목록
    루트의 이름이 "bin"인 동안:
        bin_사슬에 루트 추가
        루트 = 루트의 상위 폴더

    만약 Windows:
        설치판 = exe_폴더/installed.txt 또는 루트/installed.txt 가 있음
        만약 설치판:
            prefs_폴더 = 문서폴더/UtauV
            데이터_폴더 = prefs_폴더/Data
        아니면 만약 루트 ≠ exe_폴더:
            prefs_폴더 = 루트
            데이터_폴더 = 루트/Data
            레거시_소스 = bin_사슬 + [루트]
        아니면:
            prefs_폴더 = 데이터_폴더 = exe_폴더
    ... (macOS, Linux는 표대로)
    OPENUTAU_DATA_PATH 환경변수가 있으면 데이터_폴더와 prefs_폴더를 그 값으로 덮어씀 (테스트용)
```

## 모르는 설정 항목 보존

UtauV에 새 설정 항목이 생기면 Rust판은 그 항목을 모른다. 이때 Rust판이 저장하면서 그 항목을 지우지 않게 한다.

```text
설정.읽기(파일):
    json = 파일 내용 (BOM 제거)
    알려진_필드는 구조체로, 나머지는 extra 맵으로 역직렬화
    마이그레이션 적용
    반환

설정.쓰기(설정, 파일):
    알려진_필드 + extra 맵을 합쳐 JSON으로 만듦 (C# 필드 순서 유지)
    파일.tmp에 UTF-8 BOM으로 씀
    파일.tmp를 파일로 교체 (실패하면 로그만 남기고 기존 파일 유지)
```

## 레거시 데이터 옮기기

UtauV는 원본 OpenUtau의 데이터를 UtauV 폴더로 옮긴다. Rust판도 같은 규칙을 따라야 UtauV와 같은 폴더를 보게 된다. 기준은 C# `LegacyDataMigration.cs`의 `entries`와 `rootEntries` 목록이다.

```mermaid
stateDiagram-v2
    [*] --> 확인
    확인 --> 건너뜀: 옮길 것 없음
    확인 --> 확인요청: 레거시 데이터 있음
    확인요청 --> 옮기는중: 사용자가 승인
    확인요청 --> 건너뜀: 사용자가 거절
    옮기는중 --> 완료: 모든 항목 성공
    옮기는중 --> 일부실패: 항목 하나라도 실패
    일부실패 --> 완료: 실패 목록을 보여 줌
    완료 --> [*]
    건너뜀 --> [*]
```

```text
레거시이전.실행(진행률):
    각 (원본_경로, 대상_경로) 항목에 대해:
        원본이 없으면 다음 항목
        대상이 이미 있으면 덮어쓰지 않고 파일 단위로 합침 (같은 이름은 원본을 건너뜀)
        옮김 실패 → 실패_목록에 추가하고 다음 항목
        진행률 보고
    비게 된 원본 폴더만 지움
    반환 실패_목록
```

데이터를 지우는 동작이므로 C#과 같이 사용자 확인 뒤에만 실행한다. 원본 파일은 옮기기에 성공한 뒤에만 지운다.

## Preferences 추가 필드

| 묶음 | 필드 |
|---|---|
| 경로·외부 도구 | AdditionalResamplerPath, FfmpegPath |
| 자동저장 | Autosave(문자열, 기본 BackupFile), AutosaveIntervalSec(기본 30) |
| 글꼴·외형 | NoteFontFamily, UiCornerRadius, ButtonCornerRadius, NoteCornerRadius(2), NoteOpacity(1), NoteHighlightThickness(1), TrackColorOpacity(1), UseTrackColorInPianoRoll, UseCustomSingerTheme(true), PianoRollBackgroundImage, PianoRollBackgroundOpacity(0.5) |
| 재생 연출 | ShowRainbowEffect, ShowPlaybackNoteOrbit, ShowPlaybackPortraitSpin, PlaybackHighlightFadeInPerSecond(8.0), PlaybackHighlightFadeOutPerSecond(6.2), PlaybackNoteBounceHeight(12.0), PlaybackNoteBounceDuration(0.25) |
| 재생 성능·세로 따라가기 | LowPerformanceMode, WindowsRenderBackend, PlaybackUpdateRate(66), ShowPlaybackVerticalFollow, PlaybackVerticalFollowMargin(1.5), PlaybackVerticalFollowDamping(3), PlaybackVerticalFollowMaxStep(1.5) |
| 편집·표시 | UseSingerFlyout, ShowPhonemePanel, PitchEditMode, PitchEditDim(59), DiffSingerBarStyle, ShowWaveformPhraseBoundaries, DiffSingerShowRenderPhraseBoundaries |
| 렌더 | ExtendEndingPhonemes |
| DiffSinger | DiffSingerTakeLock, DiffSingerAutoSP, DiffSingerAutoSPMs(40), DiffSingerLocalRetaking |
| XPB | ExperimentalCrossPitchBlend, CrossPitchBlendMode(0) |
| 립싱크 | LipSyncEnabled(true), LipSyncInterpolation |

괄호 안은 기본값이다. 기본값 변경: `ThemeName`은 "Graphite", `PreferPortAudio`는 null. 제거: `DefaultSnapCurve`. 정확한 목록과 순서는 C# `Preferences.cs`의 `SerializablePreferences`를 기준으로 맞춘다.

## 구현 순서

1. `SerializablePreferences`에 필드를 추가하고 `extra` 맵을 붙인다. **완료.** 실제로 더한 필드는 45개다(표와 C# 대조). `DefaultSnapCurve`는 UtauV처럼 없앴고, 곡선 선택 시작점은 스냅이 켜져 있으면 늘 스냅한다(UtauV `CurveSelectionState.Begin`). 원본에만 있는 `UiScale`은 남긴다(B-01). 모르는 키는 저장 때 JSON 끝에 붙는다.
2. 저장을 임시 파일 교체 방식으로 바꾼다. **완료.**
3. `PathManager`를 위 표대로 고친다. **완료.** 표와 다른 점: 포터블이 자기 prefs.json 없이 처음 실행되고 `문서\UtauV\prefs.json`이 있으면 설치판 폴더를 그대로 쓴다(사용자 요청으로 OpenUtau-rust에 넣은 규칙을 UtauV 폴더로 옮김).
4. `note-defaults.json` 읽기·쓰기와 레거시 `notepresets.json` 읽기를 맞춘다. **완료.** 저장 전에 폴더를 만든다.
5. 레거시 데이터 옮기기. **완료(대화상자 제외).** UtauV는 묻지 않고 자동으로 옮기므로 그대로 따랐다. prefs.json을 옮길 수 있어서 설정을 읽기 전, 창을 띄우기 전에 실행하고 진행은 로그에만 남긴다. 진행률 대화상자(`migration.*` 문자열)는 Rust 설치판·포터블이 `bin` 구조를 쓰지 않아 실행될 일이 드물어 뒤로 미룬다.
6. 캐시 다중 경로, 추가 리샘플러 경로, 가수 테마 폴더를 더한다. **완료.** 가수 테마 폴더는 경로만 있고 쓰는 곳은 P3이다.

UtauV 기본 테마 `Graphite`(와 `OpenUtau/Colors/`의 다른 UtauV 테마들)는 Rust판에 아직 없어서, 새 설치에서는 사용자 테마 기본 색으로 보인다. P3에서 옮긴다.

## 최소 검증

- `path_manager` 단위 테스트: 위 표의 Windows 세 가지 경우를 임시 폴더로 재현한다.
- `preferences` 단위 테스트: UtauV가 저장한 prefs.json(모르는 필드 포함)을 읽고 다시 썼을 때, 모르는 필드가 값 그대로 남는다.
- 레거시 이전 테스트: 대상에 같은 이름 파일이 있을 때 덮어쓰지 않는다. 중간 실패 시 원본이 남는다.
- 수동 확인: UtauV 설치판이 있는 PC에서 Rust판 설치판을 실행하면 가수 목록이 UtauV와 같다.

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-01 | Rust판의 기준 C#(원본 `ca71a3db`)이 UtauV보다 원본 커밋 169개 앞서 있다. 같은 기능이 두 쪽에서 다르게 동작할 수 있다 | 다르면 UtauV 동작을 따르고, 원본에만 있는 기능은 남긴 채 표시한다 | 단계마다 `git diff ca71a3db utauv/master -- <파일>`로 해당 C# 파일을 대조한다 |
| B-06 | 실제 UtauV 사용자의 prefs.json, 폴더 구조, .ustx가 없다. 이 PC에는 UtauV가 설치돼 있지 않다 | C# 기본값으로 만든 파일로 테스트 | 사용자가 UtauV 설치 폴더(`문서\UtauV`)의 prefs.json과 프로젝트 몇 개를 제공 (→ [P8](phase-8-검증과-출시.md)) |

## 종료 조건

위 최소 검증이 모두 통과하고, Rust판이 설정을 저장한 뒤에도 UtauV의 prefs.json이 바뀌지 않는다.
