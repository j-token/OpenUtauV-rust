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
| SVP 가져오기 옵션 | 곡선별 토글, 고급 항목 접기, 보컬 모드 대응표 | 일부(파서만) | M |
| 선택 구간 내보내기 | 선택한 구간만 오디오로 | 미확인 | S |
| 영상 내보내기 | 해상도 0.5x/1x/2x, FPS 선택, FFmpeg로 MP4 | 없음 | L |
| 립싱크 | 모음·자음 종류로 입 모양 값을 계산, 80ms 앞서 보간 | 없음 | M |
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
