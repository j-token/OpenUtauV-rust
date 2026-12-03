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
- 프레이즈 다시 만들기: `DiffSingerRetakeCommand`, 노트 메뉴 항목(트랙 렌더러가 DiffSinger일 때), Ctrl+Shift+R. 프레이즈 캐시 삭제 → 믹스 비우기 → 노트 retake +1 순서다. C#은 프레이즈 비교에서 파트 위치를 두 번 더해 위치 0인 파트에서만 맞으므로, Rust는 `LoadRenderedPitch`와 같은 비교를 쓴다. `utils::retake_hash`(C# `RetakeHash`: 17에서 시작해 노트마다 ×31+retake, 32비트 넘침 허용)를 분산 패치 키와 결과 캐시 키에 `diffsinger_retake`(int32 텐서)로 넣어, retake가 바뀌면 분산 결과를 새로 예측한다. 결과 캐시 버전도 C#처럼 2다.
- 다시 뽑기(`RerollPreservingLocks`): 노트 메뉴 마지막 항목(DiffSinger 파트이고 테이크 잠금이 켜졌을 때). `take_reroll::request` 후 파트 사전 렌더를 알린다.
- 보존 구간 브러시: 툴바 잠금 토글(DiffSinger 파트에서만 보임), 왼쪽 드래그는 칠하고 오른쪽 드래그는 지운다. 놓을 때 `SetPreservedRangesCommand` 하나로 묶고, 바뀌는 것이 없으면 명령을 만들지 않는다. 보존 구간과 드래그 미리보기를 노트 아래에 그린다.
- 트랙 헤더 렌더러 표시: 가수가 없거나 불러오지 못했으면 설정과 상관없이 `SINE`(C# `SineRenderer.IsFallbackActive`).
- 하모니 생성 계산(`openutau-doc/src/editing/harm_gen.rs`): `HarmonyAnalysis.DetectKeys`(Krumhansl 상관, 소프트맥스 신뢰도), 화음 후보·관측·Viterbi(`EstimateChords`), 스타일 프로필 4개, 성부 순서·교차 회피·음역 쪽 제약·비용식(`GenerateHarmonies`), 지속 합창 패드(`GenerateSustainedHarmonies`), 기본 음역·라벨, 멜리스마·밀도 건너뛰기, 타이밍·벨로시티 흔들기(.NET 시드 `Random`). 트랙 추가와 파트 추가를 실행 취소 묶음 하나로 한다. `HarmGenTest.cs`의 단위 테스트 6개와 끝-끝 테스트 4개를 옮겼고, 지속 합창 실행과 실행 취소 테스트를 더했다.
- AutoPitch 계산(`editing/auto_pitch.rs`, `auto_pitch_lyric.rs`, `mini_json.rs`): 설정 JSON(대소문자 구분, 타입이 틀리면 문서 전체 실패 = System.Text.Json), 어휘 JSON, 틱 격자, 특징 10/12채널·꼬리 프레임·가사 조건(vocab/class/edge/edge_class/class_edge, 쉼 ID), 추론 잡음, 청크 2048 패딩·겹침 평균·`note_idx`·선언된 입력만 넣기, 이동 평균, RDP, 강제 틱, 선택 경계 앵커, 기존 PITD와 병합·검증. 결과는 `MergedSetCurveCommand` 하나(실행 취소 한 번). 모델 캐시와 `AutoPitchUnload`(초기화 메뉴 항목)도 doc에 있다.
- AutoPitch (legacy)(`editing/auto_pitch_legacy.rs`): `config.json`(없으면 기본값을 써서 만듦, 대소문자 무시), 특징 7개·잡음, 음소 인덱스, 점 5/7개 → 피치 점과 15 ms 뒤 복귀 점, 모델 출력 크기가 설정과 다르면 출력 크기를 따름. 노트별 `SetPitchPointsCommand`를 묶음 하나로 실행한다.
- ONNX 실행(`openutau-ml/src/autopitch.rs`): `AutoPitchOnnx`(CPU 고정, 입력 이름, 메타데이터 `autopitch_config_json`·`lyric_vocab_json`, `pitd_base_residual`), `AutoPitchLegacyOnnx`(CPU, `phoneme_vocab.yaml`의 `phoneme_to_idx`, `pitch_params`).
- 앱 연결: AutoPitch 로더 등록, 노트 메뉴(HarmGen·Auto Pitch·AutoPitch (legacy))와 초기화 메뉴("AutoPitch: unload model"), Ctrl+E·Ctrl+T, 도구 막대 "Auto Pitch (Ctrl+E)" 버튼, 백그라운드 AutoPitch(진행·취소·오류 대화상자), HarmGen 대화상자.
- 여러 트랙 일괄 변경: 트랙 헤더 메뉴 "tracks.standardizesettings"(가수·음소기·렌더러·뮤트·볼륨·팬·색·트랙 표현식을 복사, 뮤트·볼륨·팬은 새 `TrackSettingsCommand`로 되돌릴 수 있음)와 "tracks.rotateselectedtracksingers". 둘 다 선택 트랙이 여럿이고 이 트랙을 포함하면 선택 트랙, 아니면 모든 트랙이 대상이다.
- `NumberSlider` 직접 입력(환경설정): 값 상자를 누르면 입력, Enter나 다른 곳 클릭으로 확정(범위로 자름, 숫자가 아니면 그대로), Escape는 취소. C# `double.TryParse`처럼 "50%" 같은 단위 붙은 글은 숫자로 보지 않는다.

AutoPitch 단계(C# `RunAsync` 순서):

```text
자산 = 캐시 또는 Dependencies/autopitchcurve 에서 로드(모델 없으면 오류 대화상자), 사이드카 설정·어휘 다시 읽기
노트 = 파트 노트(위치순), 선택이 있으면 범위 = [최소 위치, 최대 끝], 여백 = max(pad_ticks, selection_pad)
가사조건 = 설정/모델 설정, vocab인데 어휘가 비면 none
격자 = dt 간격 틱 (여백 포함) → 특징·마스크·가사 ID → 마스크가 모두 0이면 끝
잡음(설정 시) → 청크 추론(2048 미만은 쉼 프레임으로 채움, 겹침은 평균, NaN은 0)
예측 = base + residual × 강도(수동 스타일일 때) → 이동 평균 → [-1,1] → × pitd_clamp → clamp_output
점 = 마스크 구간별 RDP + 노트 시작·끝 틱(선택 범위 안) 보간값 → 선택 시 경계에 0 앵커
적용(UI 스레드) = 선택 시 기존 PITD의 범위 밖 점 + 새 점, 아니면 새 점만 → 틱 정렬·중복 제거·반올림 → MergedSetCurveCommand
```

앱 연결(앱 crate `openutau`, 아래 항목을 모두 연결했다):

- 시작 시 등록(`openutau/src/auto_pitch.rs`, `document.rs`의 등록 블록에서 부름). ml이 doc을 직접 의존하면 `Cargo.lock`이 바뀌므로, 앱에서 두 트레이트를 감싼다.
  - `openutau_doc::editing::register_auto_pitch_model_loader(Arc<dyn Fn(&Path) -> anyhow::Result<Arc<dyn AutoPitchModel>>>)`: `AutoPitchModel`의 `input_names`·`metadata`·`run(&AutoPitchInputs)`를 `openutau_ml::autopitch::AutoPitchOnnx::{load, input_names, metadata, run(features, channels, length, lyric.as_ref().map(|(n, ids)| (n.as_str(), ids.as_slice())), note_idx.as_deref(), style_id)}`로 넘긴다.
  - `register_auto_pitch_legacy_loader(Arc<dyn Fn(&Path) -> anyhow::Result<(Arc<dyn AutoPitchLegacyModel>, HashMap<String, i64>)>>)`: `AutoPitchLegacyOnnx::load(dir)`가 `(세션, 어휘)`를 돌려주고, 트레이트의 `run`은 `AutoPitchLegacyOnnx::run`을 그대로 부른다.
- 노트 메뉴(C# `PianoRoll.axaml.cs` 161–206 순서): 매크로 뒤에 "pianoroll.menu.notes.harmgen" 대화상자 항목 → `HarmGenEdit::new(config).run(doc, part_id, &selected)`(빈 선택 = 전체). 그다음 `LoadRenderedPitch`, `AutoPitchEdit`(이름 "Auto Pitch"), `AutoPitchEditLegacy::new()`("AutoPitch (legacy)"), `RefreshRealCurves` …
- 초기화 메뉴 마지막: `AutoPitchUnload`("AutoPitch: unload model").
- 단축키: Ctrl+E → `AutoPitchEdit`, Ctrl+T → `AutoPitchEditLegacy::new()`. 피아노 롤 도구 막대 버튼 "Auto Pitch (Ctrl+E)"(C# `PianoRoll.axaml` 512행).
- `AutoPitchEdit.is_async()`가 참이다. 백그라운드로 돌리려면 `auto_pitch_assets()`(오류 시 `AutoPitchLoadError{title, message}`로 오류 대화상자) → `AutoPitchJob::prepare(project, part_id, &selected)` → 작업 스레드에서 `job.compute(model, &config, &vocab, &mut |step, 3| 진행, &|| 취소)` → UI 스레드에서 `curve.apply(doc)`. 동기 실행은 `BatchEdit::run`이 이 순서를 그대로 한다.
- HarmGen 대화상자용: `HarmGenConfig`(C# 기본값과 같은 `Default`), `style_names()`, `harm_gen_default_ranges(style, n, sustained)`, `detect_keys(notes, top_n)`(조성 후보 표시), `KeyMode`.

앱 쪽 구현 메모:

- 노트 메뉴는 C#이 목록을 만든 뒤 `Insert(6)`·`Insert(9)`로 끼워 넣는 결과 순서(25개)를 그대로 쓴다. 테스트가 앞 11개와 초기화 메뉴 마지막 항목을 확인한다.
- AutoPitch 메뉴·Ctrl+E·도구 막대 "AP" 버튼은 같은 백그라운드 실행을 쓴다. 처리 중 대화상자를 닫으면 취소한다. 모델 로드 오류는 `AutoPitchLoadError`의 제목·메시지로 오류 대화상자를 띄운다. 레거시(메뉴·Ctrl+T)는 C#처럼 실행마다 새 `AutoPitchEditLegacy`로 동기 실행한다.
- HarmGen 대화상자(`views/dialogs/harm_gen.rs`, 720×620)는 `HarmGenViewModel`의 기본 음역 갱신, 성부 수·스타일·상대 음역·기본 음역 토글, 요약, 감지 조성 문구, 설정 만들기를 옮겼다. 원본의 BlankLyrics 체크 상자는 바인딩이 없어 항상 거짓이다. 트랙을 고르지 않고 OK를 누르면 "notracks" 메시지 상자를 띄운다.

### 미룬 것

| 항목 | 이유 |
|---|---|
| AutoPitch 실제 모델 대조 | 모델 파일 없이 검증할 수 있는 특징·청크·후처리·병합만 테스트했다. C#에서 같은 입력으로 뽑은 PITD 점과 대조하는 것은 P8 |
| ml이 doc 트레이트를 직접 구현 | `openutau-ml`에 `openutau-doc` 의존을 더하면 `Cargo.lock`이 바뀌어 `--locked`가 실패한다. 락 파일을 고칠 수 있으면 앱의 감싸기 코드를 ml로 옮길 수 있다 |
| 레거시 특징 잡음의 난수 | C#은 시드 없는 `Random`이라 결과가 매번 다르다. Rust는 .NET 시드 `Random`에 임의 시드를 쓴다(`seed` 필드) |
| 가수 선택 대화상자, 팀 표시, 지문 교체 제안 | AutoPitch·HarmGen 앱 연결, 트랙 일괄 변경, 슬라이더 직접 입력을 먼저 하느라 손대지 못했다. `SingerSelectorDialog`는 1080×680 창에 엔진 콤보, 검색 상자, 즐겨찾기 토글, 6열 카드 격자, 스탠딩·정보 패널까지 있는 L 규모다. C#은 이 대화상자와 팀(`USinger.Team`) 하위 메뉴를 트랙 헤더의 가수 메뉴(`TrackHeaderViewModel` 463-550행)에서 여는데, Rust는 그 메뉴 없이 가수 플라이아웃만 쓴다. 코어 쪽은 준비됐다: `Singer::team()`(`character.yaml`의 `team`), `Singer::fingerprint()`, `SingerManager::is_outdated`·`get_replacement`·`latest_version`(C# `IsOutdated`·`GetLatestVersion`). 앱 표시만 남았다 |
| 트랙 헤더 가수 메뉴의 검색·팀 하위 메뉴·"선택한 N개 트랙에 적용"(가수·음소기·렌더러) | 트랙 헤더 메뉴의 "설정 맞추기"(`StandardizeSettings`)와 "선택 트랙 가수 돌리기"(`RotateSelectedTrackSingers`)는 옮겼다(`tracks_edit.rs`, 실행 취소 한 번, 대상은 C# `GetBatchTargetTracks`). 가수 메뉴 자체가 Rust에서는 플라이아웃이라, 검색·팀·N개 적용은 가수 선택 대화상자와 함께 바꿔야 한다 |