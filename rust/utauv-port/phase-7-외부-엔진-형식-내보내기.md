# P7 외부 엔진·형식·내보내기

## 목표

NEUTRINO와 COEIROINK 가수로 렌더할 수 있고, CCS·Tssln을 가져오고, SVP를 옵션을 골라 가져오고, 피아노 롤을 영상(MP4)으로 내보내고, 가수 스탠딩이 입 모양을 따라 움직인다. 패키지 관리자는 온라인 목록에서 설치·업데이트한다.

## 의존

- 선행: P3(피아노 롤 그리기, 가수 스탠딩), P5(렌더 결과)
- 기준 C#: `OpenUtau.Core/Neutrino/*.cs`, `Hts/*.cs`, `Util/TomlData.cs`, `Coeiroink/*.cs`, `Format/Ccs.cs`, `Tssln.cs`, `SVP.cs`, `SvpImportOptions.cs`, `LipSync.cs`, `OpenUtau/Util/LipSyncBlender.cs`, `Views/VideoExportDialog`, `ViewModels/VideoExportViewModel.cs`, `PackageManager.cs`, `PackageRequirements.cs`, `ViewModels/PackageManagerViewModel.cs`, `UpdaterViewModel.cs`
- 후행: P8

## 기능 목록

| 기능 | 설명 | Rust 현황 | 규모 |
|---|---|---|---|
| HTS 라벨 공통 기반 | HTS 라벨 렌더러·음소기 공통 부분. ENUNU에 있는 것을 공통으로 뺌 | 일부(`openutau-enunu/src/onnx/hts.rs`) | M |
| NEUTRINO | 외부 NEUTRINO 실행, 라벨 음소기, 렌더러, TOML 설정 | 없음 | L |
| COEIROINK | 외부 COEIROINK 엔진용 렌더러·음소기·가나 변환 | 없음 | M-L |
| CCS 가져오기 | CeVIO 프로젝트 | 없음 | M |
| Tssln 가져오기 | VoiSona 프로젝트 | 없음 | M |
| SVP 가져오기 옵션 | 곡선별 토글, 고급 항목 접기, 보컬 모드 대응표 | 있음(옵션 대화상자) | M |
| 선택 구간 내보내기 | 선택한 구간만 오디오로 | 있음 | S |
| 영상 내보내기 | 해상도 0.5x/1x/2x, FPS 선택, FFmpeg로 MP4 | 없음(오프스크린 그리기 불가, 진행 참고) | L |
| 립싱크 | 모음·자음 종류로 입 모양 값을 계산, 80ms 앞서 보간 | 일부(계산·피아노 롤, 가수 이미지 읽기 없음) | M |
| 온라인 패키지 관리 | 레지스트리에서 설치·업데이트, 버전 보관, 요구사항 검사 | 일부(설치된 것만 나열) | L |
| 업데이터 채널 | 안정/프리릴리스, 릴리스 메타데이터 | 일부 | S-M |
| 보이스뱅크 카탈로그 | 보이스뱅크 목록 검색·설치 | 미확인 | M |

## 영상 내보내기 흐름

```mermaid
sequenceDiagram
    participant U as 사용자
    participant D as 영상 내보내기 대화상자
    participant R as 렌더 엔진
    participant P as 피아노 롤 오프스크린 그리기
    participant F as FFmpeg 프로세스
    U->>D: 해상도·FPS·파일 선택
    D->>D: FfmpegPath 확인, 없으면 거부
    D->>R: 믹스다운 WAV 렌더
    D->>F: 시작(stdin=raw RGBA, 오디오=WAV)
    loop 프레임마다
        D->>P: 시각 t의 화면 (재생 연출·립싱크 포함)
        P-->>D: RGBA 버퍼
        D->>F: 프레임 쓰기
    end
    D->>F: stdin 닫기, 종료 코드 확인
    F-->>U: MP4 (실패면 FFmpeg 오류를 보여 주고 부분 파일 삭제)
```

```text
영상내보내기.실행(설정):
    FFmpeg 경로가 없거나 실행 불가 → 거부("FFmpeg 경로를 설정하세요")
    오디오 = 믹스다운 렌더 (취소 가능)
    임시_출력 = 대상 파일 옆 임시 이름
    ffmpeg 시작
    프레임 번호 0부터 (곡 길이 × FPS)까지:
        취소되면 ffmpeg 종료, 임시_출력 삭제, 중단
        화면 = 오프스크린으로 피아노 롤 그리기(시각)
        ffmpeg에 화면 쓰기 (실패 → 오류 보관 후 중단)
    ffmpeg 종료 코드가 0이 아니면 임시_출력 삭제, 오류 반환
    임시_출력을 대상 파일로 교체
```

GPUI에서 창 없이 피아노 롤을 그리는 방법은 기존 `rust/crates/openutau/src/bin/*capture*`류 캡처 코드가 있으면 그것을 따르고, 없으면 이 단계 첫 작업으로 시험한다.

## 외부 엔진 공통 구조

```mermaid
classDiagram
    class ExternalEngine {
        +찾기() 설치경로
        +시작()
        +합성(라벨 또는 요청) 오디오
        +종료()
    }
    class NeutrinoEngine
    class CoeiroinkEngine
    class HtsLabelBuilder
    ExternalEngine <|-- NeutrinoEngine
    ExternalEngine <|-- CoeiroinkEngine
    NeutrinoEngine --> HtsLabelBuilder
```

새 crate `openutau-neutrino`, `openutau-coeiroink`를 만들고, 기존 `openutau-voicevox`가 외부 엔진을 다루는 방식을 그대로 따른다.

## 구현 순서

1. SVP 가져오기 옵션과 선택 구간 내보내기(작은 것부터).
2. CCS, Tssln 가져오기.
3. 립싱크 계산(코어)과 가수 스탠딩 입 모양 그리기.
4. 오프스크린 그리기를 시험한 뒤 영상 내보내기.
5. HTS 공통 기반을 빼낸 뒤 NEUTRINO.
6. COEIROINK.
7. 온라인 패키지 관리, 업데이터 채널, 보이스뱅크 카탈로그.

## 최소 검증

- CCS, Tssln, SVP: C# 테스트 파일(`OpenUtau.Test/Files`)을 Rust 테스트로 가져와 노트 수, 위치, 가사가 같다.
- 립싱크: 같은 음소열에서 C#과 입 모양 값 시계열이 같다.
- 영상 내보내기: 10초 프로젝트를 30fps로 내보내면 프레임 300개, 길이 10초인 MP4가 나오고, 취소하면 파일이 남지 않는다.
- NEUTRINO, COEIROINK: 설치된 PC에서 노트 4개짜리 프로젝트가 렌더된다(B-04).

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-05 | FFmpeg를 함께 배포할지, 사용자가 설치한 것을 쓸지 정해지지 않았다. 함께 배포하면 라이선스(GPL/LGPL 빌드) 확인이 필요하다 | UtauV처럼 설정의 `FfmpegPath`만 씀 | 배포 방식을 결정 |

외부 엔진 설치 문제는 B-04([P5](phase-5-렌더와-diffsinger.md#막힌-점))를 따른다.

## 종료 조건

기능 목록 항목이 모두 메뉴에서 실행되고, 위 검증 중 외부 설치가 필요 없는 것은 모두 자동 테스트로 통과한다.

## 진행

### 형식 가져오기

완료(`rust/crates/openutau-formats`):

- CCS: `src/ccs.rs`(`Ccs.cs`). XML은 기존 `roxmltree`로 읽는다.
- Tssln: `src/tssln.rs`(`Tssln.cs`). JUCE ValueTree 바이너리 파서(`JuceNodeParser`)도 함께 옮겼다. 중첩 깊이를 256으로 막아 잘못된 파일이 스택을 넘치게 하지 않게 했다.
- 둘이 같이 쓰는 클럭 ÷2, 옥타브 -1, "ー"→"-", 박자·템포 병합은 `src/project_import.rs`로 모았다.
- SVP 옵션: `svp::SvpImportOptions`(C#과 같은 11개 토글, 기본값은 모두 켬). 곡선 7개와 입 벌림, 보컬 모드, 음소 힌트, 비브라토를 C#과 같은 자리에서 끈다.
- `formats`: `ProjectFormat::Tssln`, `ProjectFormat::Ccs`를 확장자로 먼저 판별한다. `read_project_with_options`, `read_projects_with_options`를 추가했다. 기존 `read_project`, `read_projects`는 옵션 없이(모두 켬) 그대로 동작한다.
- 테스트: `OpenUtau.Test/Files`에 CCS·Tssln 파일이 없어서 C# 코드에서 값을 계산할 수 있는 최소 입력으로 노트 수·위치·길이·음높이·가사·템포·박자·트랙 이름/뮤트/솔로를 확인한다. Tssln은 테스트 안에서 ValueTree 바이트를 직접 만든다. SVP 옵션은 모두 켬, 모두 끔, 입 벌림만 끔을 확인한다.

C#을 그대로 따른 동작(원본 버그일 수 있음):

- CCS·Tssln: 파일의 첫 박자표가 0마디에 있어도 기본 4/4가 남는다. 원본이 `GroupBy(barPosition).First()`로 처음 넣은 4/4를 고르기 때문이다.
- Tssln: `PluginData`가 바이너리 속성일 때만 읽고, 자식 노드이면 그 트랙을 건너뛴다. 실제 VoiSona 파일로는 확인하지 못했다.
- Tssln: `Phoneme`은 읽기만 하고 쓰지 않는다.

미룬 것:

- SVP의 다른 동작 차이: UtauV는 `SVP`/`SVP2`를 옛 코드로 나눠 두었고, 기존 Rust 파서는 upstream(`ca71a3db`)의 통합 `SVPImporter`를 따른다. 이번에는 옵션만 넣었다. 남은 차이는 곡선 샘플 간격(upstream `sampleStep`, UtauV 1틱), SV2 노트 피치 점(UtauV는 -10/40 고정), 비브라토 길이 계산식, SV1이 `groups` 라이브러리를 읽지 않는 것, SV2가 수동 노트 범위를 무시하는 것, SV2가 없는 오디오 파일을 건너뛰는 것, 템포·박자 보정이 없는 것이다. 맞추면 기존 테스트(`missing_audio_keeps_declared_duration` 등)와 충돌하는 부분이 있어 따로 판단한다.
- "보컬 모드 대응표"와 "고급 항목 접기"는 UtauV C#(`SvpImportDialog.axaml`)에 없다. 대화상자에는 체크박스 11개만 있다.

앱 연결은 아래 "앱 연결·립싱크·영상"에서 했다.

### 앱 연결·립싱크·영상

완료:

- 형식 앱 연결(`rust/crates/openutau`)
  - `file_dialog.rs`: `PROJECT_FILES`에 `tssln`, `ccs`, 그리고 `TSSLN`, `CCS` 형식(`FilePicker.cs`). 열기·트랙 가져오기 형식 목록 끝과 끌어다 놓기 `PROJECT_EXTS`에도 넣었다.
  - `views/dialogs/svp_import.rs`: `SvpImportDialog`(폭 320, 체크박스 11개, 확인/취소, Enter/Escape). 체크박스는 메인 창이 가진 옵션(`Rc<RefCell<SvpImportOptions>>`)을 바로 고친다. C#도 대화상자가 메인 창의 `svpImportOptions`에 바인딩되어 있어 취소해도 바꾼 값이 다음에 남는다.
  - `MainWindow::ask_svp_import_options`(`AskSvpImportOptions`): 파일 중 SVP로 판별되는 것이 있으면 대화상자를 띄우고, 확인하면 옵션과 함께 이어 가고 취소하면 아무것도 하지 않는다. 열기, 트랙 가져오기, 끌어다 놓기에 연결했다. 끌어다 놓기에서 취소하면 함께 놓은 오디오도 가져오지 않는다(C#이 `return`한다).
  - `document::read_project`, `read_projects`가 `Option<&SvpImportOptions>`를 받는다. 최근 파일, 템플릿, 명령줄 열기는 `None`(모두 켬)이다.
- 선택 구간 내보내기: 이미 있었다(`MenuCommand::ExportWavRangeTo`, `ExportMixdownRange`, `AudioExport::TracksRange`/`MixdownRange`). C#처럼 끝 ≤ 시작이면 아무것도 하지 않는다.
- 립싱크
  - `openutau-core/src/lip_sync.rs`(`LipSync.cs`): `VISEMES`, `BLEND_MS`(80), `lead_tick`, `viseme_of`, `plain_vowel_of`, `viseme_at`. 언어 접두사(`^[a-z]{2}[/_]`)와 끝 숫자를 지우는 정규식은 같은 규칙의 문자열 처리로 옮겼다. 테스트는 C# 코드로 손으로 계산한 기호 20개, 음소열 10개 위치, 120BPM의 80ms 앞섬(77틱)이다.
  - `Singer` 트레이트에 `lip_sync_portraits`, `lip_sync_avatars`, `load_lip_sync_portrait`, `load_lip_sync_avatar`를 기본값(비어 있음)으로 넣었다(`USinger`의 가상 멤버와 같음).
  - `views/portrait.rs`: `LipSyncBlender`(새 이미지를 80ms 동안 불투명도 0→1로 겹친다. 섞는 중에 바뀌면 그때의 화면 위에서 다시 시작한다. 처음 바뀔 때와 보간 끔은 바로 바뀐다). C#은 `RenderTargetBitmap`에 합성하지만 여기서는 같은 순서의 이미지 층을 불투명도와 함께 겹쳐 그린다. `SingerImages`가 스탠딩·아이콘의 입 모양 이미지를 함께 읽고(`LoadLipSyncPortraits`/`LoadLipSyncAvatars`), `update_lip_sync`(`UpdateLipSync`), `compute_viseme`(`ComputeViseme`: 정지 중이면 없음, 파트가 없거나 음소 밖이면 "n")를 둔다.
  - 피아노 롤: 그릴 때마다 설정 `LipSyncEnabled`, `LipSyncInterpolation`(P3가 저장만 해 둔 것)으로 입 모양을 고르고, 섞는 동안 다음 프레임을 요청한다.
  - 가수별 입 모양 이미지: `character.yaml`의 `portrait_a`…`portrait_n`, `image_a`…`image_n`(`VoicebankConfig`, 빈 값은 무시)을 `Voicebank.lip_sync_portraits`/`lip_sync_images`에 읽고, `ClassicSinger`·`DiffSingerSinger`가 트레이트 네 메서드를 구현한다. 경로는 가수 폴더 기준이고 파일이 없으면 `None`이다(C# `LoadLipSyncPortrait`/`LoadLipSyncAvatar`). 공용 함수는 `openutau_classic::classic_singer::load_lip_sync_image`.

미룬 것:

| 항목 | 이유 |
|---|---|
| 트랙 헤더 아이콘 립싱크(`TrackHeaderViewModel.UpdateAvatarLipSync`) | 가수 이미지는 이제 읽히지만 앱 쪽은 피아노 롤만 연결했다. `SingerImages`·`LipSyncBlender`를 그대로 쓸 수 있다 |
| 영상 내보내기 | 아래 시험 결과 |

영상 내보내기 시험 결과: GPUI 0.2.2에는 창의 프레임을 CPU로 읽어 오는 공개 API가 없다. Windows 렌더러는 DirectX 스왑체인에 바로 그리고, 소스에서 GPU→CPU 복사(`D3D11_USAGE_STAGING`)는 DirectWrite 글리프 래스터화(`direct_write.rs`)에만 있다. `Application::headless()`는 창을 열지 않을 뿐 그리지 않고, 그 headless 플랫폼도 Linux에만 있다. 기존 캡처 코드(`src/bin/*capture*`)도 없다. 그래서 창 없이 피아노 롤을 그릴 수 없어 넘겼다. 대안:

1. 피아노 롤 장면은 이미 데이터(`views/paint.rs`의 `DrawList`/`DrawOp`: 사각형, 다각형, 선, 그라데이션, 그림자, 텍스트, SVG)다. 이를 CPU 래스터라이저(예: `tiny-skia`, 텍스트는 `cosmic-text`/`fontdue`)로 그리면 창 없이 RGBA 프레임을 만들 수 있다. 새 의존성이 필요해 승인이 있어야 한다. UtauV(`RenderTargetBitmap`으로 오프스크린 렌더)에 가장 가깝다.
2. 보이는 피아노 롤 창을 `Windows.Graphics.Capture`나 `PrintWindow(PW_RENDERFULLCONTENT)`로 찍는다. 창 크기·가림에 영향을 받고 Windows 전용이다.
3. GPUI를 고쳐 프레임 읽기를 넣는다(포크 유지 부담).

어느 쪽이든 FFmpeg는 설정 `FfmpegPath`만 쓴다(B-05).

### 외부 엔진

완료:

- HTS 공통 기반: 새 crate `openutau-hts`(`OpenUtau.Core/Hts/*.cs`).
  - `label.rs`: ENUNU의 `onnx/label.rs`를 옮긴 것이다.
  - `context.rs`: 노트와 음소 문맥, 라벨 줄.
  - `dictionary.rs`: `.conf`와 `.table` 읽기, `LoadG2p`.
  - `renderer.rs`: `HTSLabelRenderer`의 라벨 쓰기와 `Layout` 여백(앞뒤 한 마디).
  - `phonemizer.rs`: `HTSLabelPhonemizer`. 문장 나누기, 음절 만들기, 정렬, 캐시 폴더 `lab-{hash:x16}_htstemp`.
  - 엔진마다 다른 부분은 C#의 virtual 메서드처럼 hooks trait(`HtsRenderHooks`, `HtsPhonemizerHooks`)으로 둔다.
  - ENUNU는 `onnx/label.rs`를 재노출하고, `onnx/hts.rs`의 음이름 함수만 공통 crate에서 가져온다. 동작과 테스트는 그대로다(라벨 테스트 7개는 `openutau-hts`로 옮겼다).
- NEUTRINO: 새 crate `openutau-neutrino`(`Neutrino/*.cs`, `Util/TomlData.cs`).
  - TOML 읽기, 버전 판별(2.7.x / 3.2–4.0), 설치 폴더 찾기(`NEUTRINO` 폴더 우선).
  - 실행기: `ProcessRunner.Run`. Windows에서는 창 없이 실행하고 60초가 지나면 강제 종료한다.
  - 서버 시작: 포트 12345 / 23456.
  - 가수, 라벨 음소기(`R`, `-`, `SP`, `AP` 추가, 장음 처리, flag1 `00`).
  - 렌더러: V2.7 NSF/WORLD와 V3 경로, `smoc` 피치 평활화, 캐시 키에 StyleShift 섞기.
- COEIROINK: 새 crate `openutau-coeiroink`(`Coeiroink/*.cs`).
  - 요청서에는 HTTP라고 되어 있지만, C#은 내보낸 로컬 ONNX(duration/synth)와 pc-nsf-hifigan 보코더를 쓰므로 C#을 따랐다.
  - 가나, 토큰 계획과 프레임 배분, 멜 늘리기, metas.json과 config.yaml 읽기.
  - 모델: .NET `Random` 시드 가우스 잡음.
  - 가수, JA와 JA+ 음소기, 렌더러(`coe-{hash:x16}-6.wav`, 앞 160ms 뒤 120ms).
  - `ensure_character_files`(`EnsureCoeiroinkCharacterFiles`).
- 등록은 `openutau-voicevox`처럼 각 crate의 `register_all()`로 한다. 가수 팩토리, 렌더러(`NEUTRINO`, `COEIROINK`), 음소기 팩토리를 등록한다.
- 테스트(엔진 없이 하는 것):
  - 라벨 줄, 패딩, 모노 라벨, 정렬.
  - TOML, 버전, 설치 폴더, 타이밍 인자, 캐시 이름.
  - 가나 변환, 토큰 계획, 프레임 배분, 멜 늘리기, 음소기 위치, 가수 음소와 스타일.

C#을 그대로 따른 동작:

- HTS 음소기 키와 해상도: Rust `PhonemizerContext`에 프로젝트 key와 resolution이 없다. 그래서 C# 렌더러와 같은 key 0, resolution 480을 쓴다.
- NEUTRINO `ntyp`는 플래그 식이 아니어서 음소 플래그에 실리지 않는다. 그래서 V2.7은 사실상 늘 WORLD 경로를 탄다.
- NEUTRINO 직접 모드 WORLD는 `gen`이나 `bre` 플래그가 없으면 C#처럼 null 오류가 난다.
- COEIROINK에서 `TryParse`가 소문자로 바꾼 뒤 토큰을 읽는다. 그래서 `"k a N cl"`의 `N`은 자음 n이 된다.

미룬 것:

- NEUTRINO 서버 확인에서 `Process.GetProcessesByName`은 빼고 포트와 직접 띄운 서버만 본다. 앱 종료 때 `process::stop_all_servers()`를 불러야 한다.
- 실제 엔진 렌더 확인(B-04).

가수 종류 판별(완료): `openutau-classic/src/voicebank_loader.rs`의 `singer_type_from_name`이 neutrino·coeiroink를 받고, legacy 판별은 `metas.json`과 `model` 폴더로 COEIROINK를 알아본다. classic은 coeiroink crate를 쓸 수 없어(순환) C# `IsCoeiroinkFolder`를 직접 적었다.

앱·렌더 연결(완료):

- `openutau-render/src/renderers.rs`: `NEUTRINO`, `COEIROINK` 상수와 `supported_renderers`의 두 가수 종류. 엔진 crate의 같은 이름 상수(`openutau_neutrino::NEUTRINO`, `openutau_coeiroink::COEIROINK`)와 문자열이 같다. 엔진 crate가 `openutau-render`에 의존해서 render 쪽이 엔진 crate 상수를 쓸 수 없으므로 둘 다 남겼다. 엔진 crate가 `openutau_render::renderers::{NEUTRINO, COEIROINK}`를 다시 쓰게 하면 하나로 줄일 수 있다.
- `openutau/Cargo.toml`에 두 crate path 의존(`Cargo.lock`은 `--offline`으로 갱신), `document::register_phonemizers_and_singers`에서 `register_all()` 두 개.
- `document::search_all_singers`: 있는 가수 폴더(`singers_paths`)마다 `ensure_character_files`를 부른 뒤 `SingerManager::search_all_singers`. 시작 시 검색과 새로 고침 세 곳(환경 설정, 가수 대화상자, 가수 플라이아웃)이 모두 이것을 쓴다.
- 메인 창이 닫힐 때(`on_closing`) `openutau_neutrino::process::stop_all_servers()`.
- 가수 종류 목록: 플라이아웃 칩 순서(`SingerFlyoutViewModel.TypeOrder` 7개), 가수 대화상자의 목록 순서와 "가수 종류 설정" 메뉴(C#처럼 `neutrino`까지, `coeiroink`은 없음), 샘플 재생(COEIROINK도 폴더에서 소리 파일을 고름), character.yaml 검사기의 `singer_type` 값(6개).
