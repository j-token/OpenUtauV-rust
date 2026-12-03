# P2 프로젝트 파일 호환

## 목표

UtauV에서 저장한 .ustx를 Rust판으로 열고 다시 저장한 뒤 UtauV로 열면 원래와 같은 프로젝트가 된다. Rust판이 아직 쓰지 않는 필드도 지워지지 않는다.

## 의존

- 선행: P1
- 기준 C#: `OpenUtau.Core/Format/USTx.cs`, `Ustx/UNote.cs`, `UPart.cs`, `UTickRange.cs`, `UTrack.cs`, `USinger.cs`, `ThirdParty/SimplexNoise.cs`
- 후행: P3~P6 (새 필드를 실제 기능으로 씀)

## 확인한 사실

- ustx 버전은 양쪽 모두 0.10이고, YAML 키 이름 규칙도 양쪽 모두 snake_case다(C# `Yaml.cs`의 `UnderscoredNamingConvention`).
- 교차합성 표현 키가 다르다. UtauV는 `xsyc`(`USTx.cs:40`), Rust판은 `clry`(`openutau-core/src/ustx/mod.rs:47`)를 쓴다. UtauV C#에는 `clry`를 읽는 코드가 없다.

## 차이 목록

| 필드 | 위치 | Rust 현황 | 처리 |
|---|---|---|---|
| 교차합성 표현 `xsyc` | 프로젝트 표현 목록, 트랙·음소 표현 값 | `clry` | UtauV처럼 `xsyc`만 쓴다. `clry` 변환은 없다(사용자 결정 "원본을 최대한 따른다", 2026-12-03) |
| `preserved_ranges` (start, end) | UPart | 없음 | 필드 추가. 기능은 P5 |
| `diff_singer_retake` (정수) | UNote | 없음 | 필드 추가. 기능은 P5 |
| 비브라토 `variation`, `pitch_variation`(0~2), `variation_freq`(0.1~8), `variation_seed` | UVibrato | 없음 | 필드와 범위 보정 추가. 렌더 반영은 P4 |
| 가수 종류 Neutrino(7), Coeiroink(8) | USinger | 없음 | 열거값 추가. 엔진은 P7 |
| 트랙 `phonemizer` 저장 값 | UTrack | 미확인 | C#이 `Phonemizer.Id`로 바꿨는지 대조하고 맞춤 |
| 그 밖의 모르는 키 | 모든 구조체 | 버려짐(추정) | 보존 맵 추가 |

## 구현 트리

```text
openutau-core/src/
  ustx/mod.rs            XSYC 상수, CLRY는 읽기 별칭으로만 남김
  ustx/note.rs           UVibrato 변형 필드 4개, diff_singer_retake
  ustx/part.rs           preserved_ranges: Vec<UTickRange>
  ustx/tick_range.rs     UTickRange (새 파일)
  ustx/singer.rs         USingerType::Neutrino, Coeiroink
  format/ustx.rs         읽기 때 clry→xsyc 변환, 각 구조체에 extra 보존 맵
  util/simplex_noise.rs  C# ThirdParty/SimplexNoise.cs 포팅 (P4의 비브라토 변형이 씀)
```

## 읽고 쓰는 흐름

```mermaid
sequenceDiagram
    participant F as .ustx 파일
    participant R as ustx::from_yaml
    participant M as UProject
    participant W as ustx::to_yaml
    F->>R: YAML
    R->>R: 알려진 키는 필드로, 모르는 키는 extra로
    R->>R: clry 표현을 xsyc로 이름 변경
    R->>M: 프로젝트
    M->>W: 저장 요청
    W->>W: 필드 + extra를 C# 순서대로
    W->>F: YAML (xsyc만 씀)
```

```text
ustx.읽기(텍스트):
    파일 = YAML을 UstxFile로 (모르는 키는 각 구조체의 extra로)
    만약 버전 > 0.10: 중단("프로젝트 파일이 이 프로그램보다 새 버전입니다")
    표현_목록에서 키가 "clry"인 항목:
        "xsyc"가 이미 있으면 clry 항목을 버림
        아니면 키를 "xsyc"로 바꿈
    모든 트랙·음소 표현 값에도 같은 규칙 적용
    반환 프로젝트

ustx.쓰기(프로젝트):
    각 구조체를 C# 필드 순서대로 쓰고, 그 뒤에 extra를 원래 순서대로 씀
```

## 구현 순서

1. 각 ustx 구조체에 모르는 키 보존(`#[serde(flatten)] extra`)을 붙이고 round-trip 테스트를 먼저 만든다.
2. `xsyc`와 `clry` 변환을 넣는다.
3. 표의 필드를 추가한다. 값 범위 보정은 C# 속성 setter와 같게 한다.
4. `SimplexNoise`를 옮긴다. C#과 같은 시드에서 같은 값을 내는지 테스트한다.
5. 트랙 `phonemizer` 저장 값을 대조해 맞춘다.

## 최소 검증

- round-trip 테스트: UtauV 기능을 모두 쓴 샘플 .ustx를 읽고 쓴 결과가 원본과 의미상 같다(키 순서와 따옴표 차이는 허용).
- `clry`만 있는 원본 OpenUtau 프로젝트를 열면 교차합성 곡선이 `xsyc`로 보인다.
- SimplexNoise 테스트: C#에서 뽑은 값 10개와 소수점 6자리까지 같다.

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-02 (해결) | `xsyc`로 저장한 파일은 원본 OpenUtau에서 교차합성 곡선이 사라진다 | — | 2026-12-03 사용자 결정: UtauV를 최대한 따른다. `xsyc`만 쓰고 읽는다 |

## 진행 (2026-12-03)

완료: `xsyc`, required 표현식 22개, `UTickRange`·`preserved_ranges`, `diff_singer_retake`, 비브라토 변형 필드와 범위 보정, 새 노트의 `variation_seed`, 가수 종류 Neutrino·Coeiroink, 음성 색 옵션 생성, 자동 저장 `.tmp` 교체와 RecoveryPath 조건, 가져온 보컬 모드 판별을 UtauV `MainWindow.IsImportedVocalModeCurve` 규칙으로 변경. 모르는 키는 프로젝트·트랙·파트·노트·음소 오버라이드에서 `$unknown_keys`로 보존한다(serde flatten은 숫자처럼 보이는 문자열을 바꾸고 인라인 출력을 깨서 쓰지 않음). 트랙 `phonemizer` 값은 이미 C#과 같다.

SimplexNoise와 `VibratoPreset`의 변형 필드는 P4에서 넣었다. 비브라토 변형은 UtauV 렌더도 쓰지 않아 렌더는 그대로다.

미룬 것: `UPhoneme.ValidateDuration` 재작성·ExtendEndingPhonemes(P5), `UVoicePart.FailPhraseSource`, `MarkSingerUsed`, 사인파 렌더러 폴백, USinger 런타임 멤버(팀, 립싱크 초상화, 지문, 버전 확인), Neutrino·Coeiroink 렌더러·가수 팩토리와 가수 종류 UI 목록(P7).

샘플 .ustx가 부족하면 B-06([P1](phase-1-호환성-기반.md#막힌-점))을 따른다.

## 종료 조건

위 세 검증이 통과하고, UtauV로 다시 연 프로젝트에서 보존 구간, 비브라토 변형, 교차합성 곡선이 그대로 보인다.
