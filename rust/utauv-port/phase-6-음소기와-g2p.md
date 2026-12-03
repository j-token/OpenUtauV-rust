# P6 음소기와 G2P

## 목표

UtauV에만 있는 DiffSinger 음소기 5종이 Rust판에서 C#과 같은 음소열과 길이를 낸다.

## 의존

- 선행: P2
- 기준 C#: `OpenUtau.Core/DiffSinger/Phonemizers/DiffSingerRefinedPhonemizer.cs`(1377줄), `DiffSingerThaiPhonemizer.cs`, `DiffSingerRussianHhsktPhonemizer.cs`, `DiffSingerSpanishPlusPhonemizer.cs`, `DiffSingerBrapaPhonemizer.cs`, `G2p/ThaiG2p.cs`, `G2p/RussianHhsktG2p.cs`, `G2p/Data/*.zip`, `DiffSingerFrenchMillefeuillePhonemizer.cs`
- 후행: P8

## 기능 목록

| 음소기 | 필요한 것 | Rust 현황 | 규모 |
|---|---|---|---|
| DiffSinger Refined | word_div·word_dur 입력, Rhythmizer | 없음 | L |
| DiffSinger Thai | Thai G2P 팩 `g2p-th.zip`(13.5MB) | 없음 | M |
| DiffSinger 러시아어 hhskt | G2P 팩 `g2p-ru-hhskt.zip`(5.4MB) | 없음 | M |
| DiffSinger Spanish Plus | 기존 스페인어 G2P | 없음 | S-M |
| DiffSinger Brapa(브라질 포르투갈어) | 기존 포르투갈어 G2P | 없음 | M |
| French Millefeuille 리에종 | UtauV가 고친 리에종 규칙 | 일부 | S |
| Plugin.Builtin 음소기 수정분 | ENtoJA, EnXSampa, EnglishCpV/VCCV, GermanVCCV, SpanishVCCV, SpanishMakkusan, SyllableBased, ArpasingPlus, njokis 템플릿 등 | 미확인 | 각 S-M |

## 구성

```mermaid
flowchart LR
    REG[음소기 목록 등록] --> BASE[DiffSinger 기본 음소기 base.rs]
    BASE --> REF[refined.rs]
    BASE --> TH[thai.rs]
    BASE --> RU[russian_hhskt.rs]
    BASE --> ES[spanish_plus.rs]
    BASE --> PT[brapa.rs]
    TH --> PACK[g2p/pack.rs 팩 로더]
    RU --> PACK
    PACK --> ASSET[(G2P zip 자산)]
```

새 음소기는 모두 `openutau-diffsinger/src/phonemizer/`에 두고, 기존 `base.rs`의 언어 목록과 G2P 연결 방식을 그대로 쓴다. G2P 팩은 이미 있는 `openutau-phonemizers/src/g2p/pack.rs` 형식(dict.txt, g2p.onnx, phones.txt)을 쓴다.

## 의사코드

```text
Refined음소기.처리(노트들, 가수):
    단어들 = 노트를 가사 단위로 묶음 (+, +~ 이음 노트는 앞 단어에 붙임)
    각 단어 음소 = 사전 또는 G2P로 변환
    word_div = 각 단어의 음소 수
    word_dur = 각 단어의 노트 길이 합(프레임)
    길이_모델 입력 = 음소, 언어 ID, word_div, word_dur
    음소_길이 = 길이_모델 실행
    만약 모델 실행 실패: 반환 오류(가수 이름, 모델 경로)
    음소_길이를 단어 경계에 맞춰 반올림하고 합이 word_dur와 같게 보정
    반환 음소 목록과 위치
```

정확한 묶음 규칙과 보정 방식은 C# `DiffSingerRefinedPhonemizer.cs`를 따른다.

## 구현 순서

1. G2P 자산 배포 방식을 정한다(B-03).
2. Spanish Plus와 Brapa처럼 기존 G2P를 쓰는 음소기부터 옮긴다.
3. Thai와 러시아어 hhskt를 G2P 팩과 함께 옮긴다.
4. Refined를 옮긴다.
5. French Millefeuille 리에종과 Plugin.Builtin 수정분을 대조해 반영한다.

## 최소 검증

- 음소기마다 C#에서 만든 기대값(가사 → 음소열, 위치) 20개 이상을 Rust 테스트로 옮겨 모두 일치한다.
- G2P 팩: 사전에 없는 단어 10개의 G2P 결과가 C#과 같다.
- 시험용 보이스뱅크가 있으면 각 음소기로 짧은 프레이즈를 렌더해 들어 본다(B-04, [P5](phase-5-렌더와-diffsinger.md#막힌-점)).

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-03 | Thai와 hhskt G2P 팩은 C# 리소스에 들어 있는 큰 zip이다. Rust 바이너리에 넣을지, 첫 사용 때 받을지, 라이선스상 다시 배포해도 되는지 정해지지 않았다 | 개발 중에는 C# 소스 트리의 zip을 경로로 읽음 | 각 팩의 라이선스를 확인하고 배포 방식(바이너리 포함 또는 다운로드)을 결정 |

## 종료 조건

음소기 5종이 음소기 목록에 나타나고, 위 기대값 테스트를 모두 통과한다.

## 진행

### 끝난 것 (openutau-phonemizers)

- B-03 자산: `g2p-th.zip`, `g2p-ru-hhskt.zip`, `g2p-brapa.zip`, 새 `g2p-fr-millefeuille.zip`이 모두 `OpenUtau.Core/G2p/Data/`에 있다. 다른 팩과 같이 `include_bytes!`로 바이너리에 넣는다. 배포·라이선스 결정은 남아 있다(hhskt는 MIT로 표기됨).
- G2P 팩: `g2p::thai_g2p`, `g2p::russian_hhskt_g2p`, `g2p::brapa_g2p`(`ThaiG2p.cs`, `RussianHhsktG2p.cs`, `BrapaG2p.cs`). C#처럼 태국어 사전은 탭 구분이라 읽히지 않고 `phones.txt`도 칸이 여러 개라 기호 형식이 없다. 모든 단어를 모델이 예측한다.
- zip 텍스트의 UTF-8 BOM을 C# `StreamReader`처럼 뗀다(hhskt 사전 첫 줄 `ххскт`).
- `diffsinger_rules` 모듈: 모델이 필요 없는 규칙을 C#과 같게 옮기고 단위 테스트를 붙였다.
  - `thai`, `russian_hhskt`: 클래스 이름, 사전 이름, 언어 코드, 모음·자음 목록.
  - `spanish_plus::process`: `DiffSingerSpanishPlusPhonemizer.Process`(`'` 성문 폐쇄음, b·d·g 약화).
  - `french_millefeuille::post_process_word_symbols`: 리에종(`PostProcessWordSymbols`).
  - `refined`: `dsRefPhoneme`, `phPerNote`, 사전 `replacements`의 single/merge/split/many-to-many, 언어 접두사, `ApplyPhonemeReplacements`, `EditTimedPhonemes`의 길이 계산.
  - `brapa`: `EditPhonemesForWord`(s9·r9·cl 연음), `ApplyDurationBasedReplacements`(짧은 a·i·u 약화).

### 끝난 것 (openutau-diffsinger 등록)

- `phonemizer/base.rs` `LANGUAGES`: Thai(`DIFFS TH`), RussianHhskt(`DIFFS RU HHSKT`), Spanish+(`DIFFS ES+`, `Behaviour::SpanishPlus`로 `spanish_plus::process` 호출)를 추가했다. Millefeuille은 `Behaviour::FrenchMillefeuille`로 C#처럼 토큰 필터 직후 `post_process_word_symbols`를 부른다.
- `phonemizer/refined.rs`: `DiffSingerRefinedPhonemizer.cs`의 모델 파이프라인과 유일한 하위 클래스 Brapa(`DiffSingerRefTestPhonemizer`, `DIFFS BRAPA`, `PT`, `HAI-D`)를 옮겨 등록했다. C#과 같게 `dsdur/dsconfig.yaml`이 있을 때만 `dsdur`를 루트로 쓰고, 첫 사전만 읽으며 깨진 사전은 로그만 남긴다. 설정·언어 ID·음소 목록·모델 로드 실패도 로그만 남기고 음소기는 모델 없이 남는다(`phonemes` 키가 없으면 C#처럼 오류). 언어 접두사는 `use_lang_id`일 때만 붙이고, 앞 패딩은 Auto SP와 무관하게 500ms, `word_dur`는 `framesBetweenTickPos`처럼 위치별로 버린 뒤 뺀다. 결과는 단어별 `EditPhonemesForWord`(다음 단어의 편집 전 음소 참조), 시간 결과의 `EditTimedPhonemes` 두 단계로 편집하고, 찾지 못한 단어는 결과에 넣지 않는다. `lang_code`에 `pt`를 추가했다.
- 테스트: 등록 목록, 속성, `lang_code`, Spanish+ 결과 재작성, 루트 경로 선택, `framesBetweenTickPos` 버림, 깨진 사전, 언어 접두사, 단어 분할 오류 메시지. 모델 실행 경로는 시험용 보이스뱅크가 없어 검증하지 못했다.

### 끝난 것 (Korean C+V)

- `builtin/korean_cplusv.rs`: UtauV의 `KoreanCPlusVPhonemizer.cs`(`OpenUtau.Plugin.KoreanCplusV.KoreanCVPhonemizer`, `Korean C+V Phonemizer`, `KO C+V`, `SODAsoo`, `KO`)를 옮겨 `builtin_factories`에 등록했다. 팩토리 id는 C# 전체 형식 이름이라 `OpenUtau.Plugin.Builtin.` 접두사가 아니다.
- `KoreanPhonemizer` 래퍼 위에 `BaseKoreanPhonemizer.Process` 순서(발음 힌트 → 로마자 변환 → `ConvertPhonemes`)를 직접 구현했다. `GenerateEndSound`가 `ConvertPhonemes`와 같아 한글 여부와 무관하게 같은 경로다. 이웃 노트의 발음 힌트를 문맥으로 쓰는 `GetNoteText`를 따르려고 공용 `base_korean_process`(이웃을 가사 문자열로만 넘김)는 쓰지 않았다. 싱어가 없어도 발음 힌트가 없으면 C#처럼 동작한다.
- 자체 음운 규칙(연음, ㅎ 축약·탈락, 비음화, 유음화, ㄹ→ㄴ, 경음화), 음절 분할 타이밍, 이중모음 폴백(전체 → 반모음+주모음 → 단모음+주모음 → 전체 첫 후보)과 `TryGetMappedOto` 조회 순서를 C#과 같게 옮겼다.
- `kr-CpV-dict.yaml`: 싱어가 Found·Loaded이고 위치가 있으면 싱어 폴더에 C# 기본 내용(BOM 없는 UTF-8)으로 만들고, 정적 캐시를 경로·수정 시각으로 비교해 바뀌면 다시 읽는다. C#의 줄 단위 파서(인라인 `#` 주석, 따옴표, `[ , ]` 토큰), 단어 전체 키와 앞뒤 노트를 붙인 문맥 키(앞+현재+뒤, 앞+현재, 현재+뒤)를 같게 옮겼다. 파일을 만들 수 없으면 C#처럼 오류로 끝난다.
- 테스트: 등록 속성, 한 노트 여러 음절 위치, 노트 간 음운 규칙, 이웃 발음 힌트 문맥, 이중모음 폴백 4종, 사전 자동 생성·문맥 키, 수정 시각 변경 시 다시 읽기(BOM·CRLF·주석), 토큰 → 음절 변환. 기대값은 C# 코드에서 직접 읽은 값이다.

### 남은 것

- **Plugin.Builtin:** `SyllableBasedPhonemizer.cs`의 보이스 컬러별 `ValidateAlias`/`HasOto` 폴백(#2014, `fix c+v`)도 옮기지 않았다. SBP 차이에는 원본이 더 새로운 부분(YAML 감시, 재색인)이 섞여 있어 줄 단위로 가려야 한다.
- Refined C#은 `phonemeSymbols`와 치환 사전을 싱어가 바뀌어도 비우지 않는다(이전 싱어 값이 남음). Rust는 싱어마다 새로 만든다.
- **원본이 더 새로운 차이(B-01 결정 필요):** ArpasingPlus, EnXSampa, SpanishVCCV, njokis 템플릿, Vietnamese, `DiffSingerG2pPhonemizer`의 접두사 선택, Japanese `ん`→`N`은 UtauV가 고친 것이 아니라 UtauV에 없는 원본 수정이다. Rust는 원본 쪽을 유지했다.
- French CVVC/VCCV, Italian 차이는 공백뿐이고, EnunuOnnx HTS는 Rust에 Enunu가 없어 해당 없음.
- C#에서 뽑은 기대값 20개 이상 비교는 C# 실행 환경이 없어 하지 못했다. 테스트 기대값은 C# 코드와 팩 사전에서 직접 읽은 값이다.
