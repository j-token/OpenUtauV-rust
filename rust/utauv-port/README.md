# UtauV Rust 포팅 로드맵

## 목표와 범위

`rust/` 아래의 OpenUtau Rust·GPUI 포팅을 UtauV(emeraldsingers/UtauV)와 같은 앱으로 만든다. 기준 소스는 이 저장소 루트의 C# 코드이며, `utauv` 원격의 master(`d2d3ffe2`)와 같다.

- **포함:** UtauV가 원본 OpenUtau에서 갈라진 뒤(`ec6c4b2e`) 직접 바꾼 내용. 커밋은 480개이고, 원본에서 가져온 `upstream:` 커밋 155개는 뺀 수다.
- **제외:** C# 빌드와 배포(`build.yml`, `release-to-utauv-repo.yml`, Discord 알림, auto-merge), 웹(wasm) 빌드, C++ worldline. Rust의 worldline은 순수 Rust로 다시 짠 것이라 C++ 변경과 무관하다.
- **가정:** Rust 포팅의 기준 C#은 원본 OpenUtau `ca71a3db`로, UtauV보다 원본 커밋이 169개 더 들어 있다. 같은 동작이 두 쪽에서 다르면 UtauV 동작을 따른다(→ [B-01](phase-1-호환성-기반.md#막힌-점)).
- **표기:** "Rust 현황"은 키워드 검색과 일부 파일 확인으로 판정했다. "없음"은 그 키워드를 찾지 못했다는 뜻이고, 다른 이름으로 이미 있을 수 있다.

## 단계 의존 관계

```mermaid
flowchart TD
    P0[P0 저장소와 앱 정체성] --> P1[P1 설정·데이터 폴더 호환]
    P1 --> P2[P2 프로젝트 파일 호환]
    P2 --> P3[P3 화면과 재생 연출]
    P2 --> P4[P4 편집 기능]
    P2 --> P5[P5 렌더와 DiffSinger]
    P2 --> P6[P6 음소기와 G2P]
    P5 --> P7[P7 외부 엔진·형식·내보내기]
    P3 --> P7
    P3 --> P8[P8 검증과 출시]
    P4 --> P8
    P6 --> P8
    P7 --> P8
```

P3, P4, P5, P6은 P2가 끝나면 서로 기다리지 않고 동시에 진행할 수 있다. P7의 영상 내보내기와 립싱크는 P3의 피아노 롤 그리기와 P5의 렌더 결과를 함께 쓴다.

## 단계 요약

| 단계 | 결과 | 선행 | 주요 막힘 |
|---|---|---|---|
| [P0](phase-0-저장소와-앱-정체성.md) | UtauV(Rust)라는 이름으로 빌드·설치·릴리스되고, 원본 OpenUtau(Rust)와 나란히 설치된다 | 없음 | B-07 이름과 로고 사용 |
| [P1](phase-1-호환성-기반.md) | UtauV 설치판·포터블판의 설정과 가수·리샘플러를 그대로 읽고 쓴다. UtauV 전용 설정 항목도 잃지 않는다 | P0 | B-01 기준선 차이, B-06 실제 사용자 파일 |
| [P2](phase-2-프로젝트-파일-호환.md) | UtauV에서 만든 .ustx를 열고 저장해도 UtauV 전용 필드가 남는다 | P1 | B-02 `xsyc`와 `clry` |
| [P3](phase-3-화면과-재생-연출.md) | 보기 메뉴, 재생 연출 6종, 테마 9종, 외형 설정, 설정 창, 트랙 헤더가 UtauV와 같다 | P2 | B-08 GPUI 애니메이션 성능 |
| [P4](phase-4-편집-기능.md) | AutoPitch, 하모니 생성, 비브라토 변형, 일괄 편집, 가수 선택 대화상자가 동작한다 | P2 | 없음 |
| [P5](phase-5-렌더와-diffsinger.md) | DiffSinger 테이크 잠금, 보존 구간, Auto SP, 끝 음소 연장, 사인파 모음, Cross Pitch Blend, 자동저장 모드가 동작한다 | P2 | B-04 DiffSinger 시험용 모델 |
| [P6](phase-6-음소기와-g2p.md) | Refined, Thai, 러시아어 hhskt, Spanish Plus, Brapa 음소기가 동작한다 | P2 | B-03 G2P 자산 |
| [P7](phase-7-외부-엔진-형식-내보내기.md) | NEUTRINO, COEIROINK, CCS·Tssln 가져오기, SVP 옵션, 영상 내보내기, 립싱크, 온라인 패키지 관리가 동작한다 | P3, P5 | B-04 외부 엔진, B-05 FFmpeg |
| [P8](phase-8-검증과-출시.md) | UtauV와 나란히 비교한 회귀 검증을 통과하고 첫 릴리스를 낸다 | P3, P4, P6, P7 | B-06 실제 사용자 파일 |

## 구현 경계

```mermaid
flowchart LR
    subgraph 참고["참고 (수정하지 않음)"]
        CS[C# UtauV 소스]
    end
    subgraph Rust["rust/crates"]
        CORE[openutau-core<br/>경로·설정·ustx]
        DOC[openutau-doc<br/>명령·자동저장]
        REN[openutau-render<br/>렌더·사인파·XPB]
        DS[openutau-diffsinger<br/>테이크 잠금·음소기]
        PH[openutau-phonemizers<br/>G2P]
        FMT[openutau-formats<br/>SVP·CCS·Tssln]
        ENG[새 crate<br/>neutrino·coeiroink]
        UI[openutau<br/>GPUI 화면]
    end
    CS -. 동작 기준 .-> Rust
    CORE --> DOC --> REN --> DS
    CORE --> FMT
    PH --> DS
    ENG --> REN
    DOC --> UI
    REN --> UI
```

새 기능은 이미 있는 crate에 넣는다. 새 crate는 기존 crate와 겹치지 않는 외부 엔진(NEUTRINO, COEIROINK)에만 만든다.

## 공통 완료 기준

모든 단계는 아래를 만족해야 끝난 것으로 본다.

1. 옮긴 C# 기능마다 Rust 파일 머리에 원본 C# 파일 경로를 적는다(기존 포팅 관례).
2. `cargo test --workspace --locked`와 `cargo clippy --workspace --locked -- -D warnings`가 통과한다.
3. 설정이나 프로젝트 파일을 바꾸는 기능은 UtauV가 만든 파일을 읽고 다시 저장했을 때 UtauV가 그 결과를 다시 열 수 있어야 한다.
4. 화면 기능은 `rust/screenshots/`에 UtauV와 나란히 찍은 비교 스크린샷을 남긴다.
5. `utauv` 원격을 병합하는 커밋과 포팅 커밋을 섞지 않는다.

## 원본 UtauV 변경 따라가기

UtauV에 새 커밋이 생기면 아래 순서로 따라간다.

1. `git fetch utauv && git merge utauv/master`. 이 병합은 C# 파일만 바꾼다.
2. `git diff <이전 utauv 커밋> utauv/master --stat`에서 바뀐 기능을 찾는다.
3. 이 로드맵 표에 항목을 추가하거나, 진행 중인 단계에 넣는다.

## 단계 문서

- [P0 저장소와 앱 정체성](phase-0-저장소와-앱-정체성.md)
- [P1 설정·데이터 폴더 호환](phase-1-호환성-기반.md)
- [P2 프로젝트 파일 호환](phase-2-프로젝트-파일-호환.md)
- [P3 화면과 재생 연출](phase-3-화면과-재생-연출.md)
- [P4 편집 기능](phase-4-편집-기능.md)
- [P5 렌더와 DiffSinger](phase-5-렌더와-diffsinger.md)
- [P6 음소기와 G2P](phase-6-음소기와-g2p.md)
- [P7 외부 엔진·형식·내보내기](phase-7-외부-엔진-형식-내보내기.md)
- [P8 검증과 출시](phase-8-검증과-출시.md)
