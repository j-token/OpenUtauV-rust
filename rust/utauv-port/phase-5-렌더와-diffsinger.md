# P5 렌더와 DiffSinger

## 목표

UtauV의 렌더 관련 기능(DiffSinger 테이크 잠금과 보존 구간, Auto SP, 끝 음소 연장, 사인파 모음, Cross Pitch Blend, 자동저장 모드)이 같은 소리와 같은 동작을 낸다.

## 의존

- 선행: P2 (`preserved_ranges`, `diff_singer_retake` 필드)
- 기준 C#: `DiffSinger/DiffSingerTake.cs`, `DiffSingerTakeComposer.cs`, `DiffSingerTakeReroll.cs`, `DiffSingerBasePhonemizer.cs`, `DiffSingerRenderer.cs`, `Commands/PreservedRangeCommands.cs`, `Render/SineRenderer.cs`, `SineVowels.cs`, `RenderPhrase.cs`, `Pipeline/PhraseSource.cs`, `SignalChain/CrossSynthDSP.cs`, `Classic/ClassicSinger.cs`, `Ustx/UPhoneme.cs`, `DocManager.cs`
- 후행: P7(립싱크와 영상 내보내기가 렌더 결과를 씀)

## 기능 목록

| 기능 | 설명 | Rust 현황 | 규모 |
|---|---|---|---|
| 테이크 잠금 | 마지막으로 확정한 결과(조건, mel, f0)를 저장하고, 다시 렌더할 때 바뀌지 않은 프레임은 그대로 둠. 기본 꺼짐 | 없음 | L |
| 보존 구간 | 사용자가 지정한 틱 구간은 다시 렌더하지 않음 | 없음 | S |
| 로컬 리테이크 후속 수정 | UtauV가 리테이크·분산 패치에 더한 수정 | 일부(`retake.rs`, `variance_patch.rs`) | S-M |
| Auto SP / 짧은 SP | 프레이즈 앞에 짧은 SP 음소 넣기(ms 설정) | 없음 | S |
| 실시간 피치 생성 서비스 | 재생 중 피치 생성과 곡선 갱신 | 미확인 | M |
| 음색 곡선 100% 초과, 임베드 혼합 제한 해제 | 범위 확장 | 미확인 | S |
| 화자 임베드 검증 | 임베드 길이와 hidden size 비교, 접미사 경고 | 일부 | S |
| 끝 음소 연장 끄기 | 꺼져 있으면 자음 길이 기준으로 길이를 자름 | 없음 | M |
| 사인파 모음·슬러·꼬리 페이드 | 가수 없는 트랙의 사인파를 모음별 음색으로 | 없음(폴백 자체는 있음) | M |
| 렌더 우선순위·프레이즈 상태 | `RenderPhrase` 재작성, 실패 처리 | 일부 | L |
| Cross Pitch Blend | 서브뱅크 피치 사다리로 두 음색을 STFT 블렌드. 모드 0 최종 피치, 1 노트 음 | 없음(XSY 블렌드는 있음) | M |
| 클래식 가수 메모리 해제 | 쓰지 않는 가수의 메모리를 풀고, oto를 원자적으로 교체 | 미확인 | S |
| 자동저장 모드 5종과 간격 | BackupFile, BackupsFolder, OverwriteAutosaveFile, SaveInPlace, Off | 일부(BackupFile 비슷한 한 가지) | S |

## 테이크 잠금 상태

```mermaid
stateDiagram-v2
    [*] --> 테이크없음
    테이크없음 --> 확정됨: 첫 렌더 완료
    확정됨 --> 부분재렌더: 노트·곡선 변경
    부분재렌더 --> 확정됨: 바뀐 프레임만 다시 뽑아 합침
    확정됨 --> 전체재뽑기: 사용자가 다시 뽑기
    전체재뽑기 --> 확정됨
    확정됨 --> 테이크없음: 가수·모델 변경 또는 잠금 끔
```

```text
테이크합성.렌더(프레이즈, 이전_테이크, 보존_구간):
    만약 잠금이 꺼짐 또는 이전_테이크 없음:
        새_결과 = 전체 렌더
        반환 새_결과를 테이크로 저장

    만약 이전_테이크의 가수·모델·화자 해시 ≠ 지금:
        이전_테이크 버림, 전체 렌더

    바뀐_프레임 = 이전 입력 해시와 지금 입력 해시를 프레임마다 비교
    바뀐_프레임에서 보존_구간 프레임을 뺌
    만약 바뀐_프레임이 비었으면: 반환 이전_테이크

    새_조각 = 바뀐_프레임 주변(경계 여유 포함)만 다시 렌더
    결과 = 이전_테이크에 새_조각을 경계에서 섞어 붙임
    결과를 테이크로 저장 (저장은 렌더가 끝난 뒤 한 번)
    반환 결과
```

경계 여유, 섞는 방식, 해시 범위는 C# `DiffSingerTakeComposer.cs`를 따른다.

## 자동저장

```text
자동저장.틱(문서, 지금):
    모드가 Off 이거나 문서가 바뀌지 않았으면 반환
    지금 - 마지막_저장 < 간격이면 반환
    대상 = 모드에 따라:
        BackupFile → 프로젝트 옆 <이름>-autosave.ustx
        BackupsFolder → Backups 폴더의 <이름>-autosave.ustx
        OverwriteAutosaveFile → 프로젝트가 -autosave 파일일 때만 그 파일, 아니면 BackupFile과 같음
        SaveInPlace → 프로젝트 파일 자체 (새 프로젝트면 BackupsFolder)
    대상에 임시 파일로 쓴 뒤 교체
    마지막_저장 = 지금
```

각 모드의 정확한 규칙은 C# `DocManager.cs`를 따른다. 원본 OpenUtau에는 "-autosave 파일에 자동저장하지 않음" 처리(#2654)가 있으므로 B-01([P1](phase-1-호환성-기반.md#막힌-점))에 따라 대조한다.

## 구현 순서

1. 자동저장 모드와 간격을 맞춘다.
2. 보존 구간 명령과 렌더 제외를 넣는다.
3. 끝 음소 연장, 사인파 모음, Auto SP를 넣는다.
4. 리테이크·분산 패치 후속 수정을 대조해 반영한다.
5. 테이크 잠금을 옮긴다.
6. Cross Pitch Blend와 클래식 가수 피치 사다리를 옮긴다.
7. 렌더 우선순위·프레이즈 상태와 실시간 피치 서비스를 대조한다.

## 최소 검증

- 테이크 잠금: 노트 하나만 바꾼 뒤 다시 렌더하면, 바뀐 노트 밖 프레임의 mel과 f0가 비트 단위로 이전과 같다.
- 보존 구간 안의 노트를 바꿔도 그 구간의 오디오가 바뀌지 않는다.
- 사인파 모음, Cross Pitch Blend: 같은 입력에서 C# UtauV와 렌더한 WAV의 상관계수가 0.99 이상이다.
- 자동저장: 모드 5종마다 저장되는 파일 위치를 단위 테스트로 확인한다.

## 막힌 점

| ID | 막힌 것 | 임시 처리 | 해결 조건 |
|---|---|---|---|
| B-04 | DiffSinger 기능을 검증하려면 실제 DiffSinger 보이스뱅크(음향·분산·피치 모델)가 필요하다. NEUTRINO, COEIROINK도 외부 설치가 필요하다(P7) | 단위 테스트는 작은 가짜 ONNX 모델로, 소리 비교는 미뤄 둠 | 사용자가 시험용 DiffSinger 보이스뱅크 하나와 설치 경로를 알려 줌 |

## 종료 조건

위 검증이 통과하고, 테이크 잠금을 켠 상태로 프로젝트를 편집·저장·다시 열어도 확정된 결과가 유지된다.
