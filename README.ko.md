<h1 align="center">xlsx6</h1>

<p align="center">
  네이티브 바이너리와 WebAssembly를 모두 지원하는 클린룸·무의존 순수 Rust 스프레드시트 계산·편집·코덱·TrueType 렌더링 엔진입니다.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/xlsx6?include_prereleases&style=flat-square"></a>
  <a href="https://www.npmjs.com/package/@aquilaxk/xlsx6-wasm"><img alt="npm" src="https://img.shields.io/npm/v/%40aquilaxk%2Fxlsx6-wasm?style=flat-square&logo=npm&label=npm"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#빠른-시작"><b>빠른 시작</b></a> ·
  <a href="#npm-및-webassembly-sdk"><b>npm SDK</b></a> ·
  <a href="#아키텍처"><b>아키텍처</b></a> ·
  <a href="#개발"><b>개발</b></a> ·
  <a href="README.md">English</a> | 한국어
</p>

`xlsx6`는 9개 크레이트로 나눈 `#![forbid(unsafe_code)]`, 외부 Cargo 의존성 0개의 순수 Rust 스프레드시트 엔진입니다. 단독 네이티브 CLI(`xlsx6`)와 `wasm32-unknown-unknown` 패키지([`@aquilaxk/xlsx6-wasm`](https://www.npmjs.com/package/@aquilaxk/xlsx6-wasm))를 함께 빌드합니다.

## 주요 기능

- **외부 Cargo 의존성 0개, 100% 안전 Rust.** `Cargo.lock`에는 워크스페이스 9개 크레이트만 들어 있습니다(`0` 서드파티 크레이트). 전체 296개 Rust 파일에서 `unsafe` 블록 `0`건, 비테스트 `.unwrap()` `0`건, 레거시 `mod.rs` `0`건, `src/` 파일 단위 `#![allow(clippy::...)]` 억제 `0`건을 강제합니다.
- **6개 로캘 508개 스프레드시트 함수.** `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES` 함수명 동기화, 동적 배열과 `#SPILL!`, 64비트 패킹 바이트코드 VM과 더티 비트보드 전파, `RobinHoodLookupIndex`, 비용 기반 쿼리 최적화기(`EXPLAIN`), 행렬·SVD·`GROUPBY`·`PIVOTBY`, 통계·재무·시계열·기호 대수 엔진을 내장합니다.
- **다중 포맷 코덱과 분석 엔진.** OOXML(`.xlsx`/`.xlsm`/`.xltx`), 레거시 BIFF8(`.xls`), OpenDocument(`.ods`/OpenFormula), RFC 4180 및 한글 CP949 CSV, HTML5/GFM/LaTeX/SQL, MS-OFFCRYPTO Agile 암호화(SHA-256/512, HMAC, FIPS-197 AES-CBC), 피벗 테이블, 자동 필터, 데이터 유효성 검사, 목표값 찾기, LP/MILP/L-BFGS-B 최적화, ETL, OLAP 큐브, 협업 CRDT 연산을 지원합니다.
- **순수 Rust TrueType 렌더링과 PDF 1.7 출력.** 자체 SFNT/TTC 파서, 8배 슈퍼샘플링 해석적 래스터라이저, BiDi/UAX #14/금칙 셰이핑, 베이스라인·프로그레시브(`SOF0`/`SOF2`) JPEG 디코더, 안티앨리어싱 벡터 차트와 스파크라인, PNG·PDF 동기화 인쇄 페이지 분할, TrueType `/FontFile2` 서브셋 내장 PDF 1.7 출력을 제공합니다.
- **비신뢰 입력 Fail-Closed 보안.** ZIP64 엔트리 수, 압축 해제 크기 상한(엔트리당 `128 MiB`, 아카이브당 `512 MiB`), 압축률 상한(`200:1`), 경로 탈출 및 중복 엔트리 차단, XML 중첩 깊이 제한, `<!DOCTYPE`/`<!ENTITY` XXE 차단을 적용합니다. **실제 통합 문서 1,135개**를 무누락 Fail-Closed로 검증했고, 비휘발성 수식 **121,655 / 121,655 (`100.000%`)** 일치를 확인했습니다.
- **결정론적 WebAssembly SDK (`@aquilaxk/xlsx6-wasm`).** 임포트 `0`개·익스포트 `22`개 `wasm32-unknown-unknown` `cdylib`(`64 MiB` 스테이징 버퍼, `--remap-path-prefix`, SHA-256 `PROVENANCE.json`), React·Vue·Web Component·WebGPU 어댑터, `host-fonts-v1` 포함 19/19 호스트 오피스 셸 `MessagePort` 임베드 RPC를 제공하며 네이티브 CLI PNG와 브라우저 WASM RGBA8 사이의 **100.000% `0-LSB`** 일치를 검증했습니다.

## 빠른 시작

네이티브 크레이트와 CLI에는 Rust `1.80+`, `@aquilaxk/xlsx6-wasm`과 로컬 스튜디오 서버에는 Node.js `24+`가 필요합니다.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/xlsx6.git
cd xlsx6
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# 수식 평가, 최적화 계획 조회, PNG 페이지 렌더링, PDF 1.7 출력, 코퍼스 검증
./target/release/xlsx6 eval artifacts/phase4_dx.xlsx --cell "P&L!E15"
./target/release/xlsx6 explain-plan artifacts/phase4_dx.xlsx
./target/release/xlsx6 render artifacts/phase4_dx.xlsx --out-dir ./out_png --dpi 144
./target/release/xlsx6 pdf artifacts/phase4_dx.xlsx --out ./out.pdf
./target/release/xlsx6 verify-corpus
./target/release/xlsx6 bench --rows 5000
```

### npm SDK 및 로컬 스튜디오

```bash
npm install @aquilaxk/xlsx6-wasm
```

저장소에서 CSP 강화 로컬 WebAssembly 스튜디오를 실행하려면 아래 명령을 씁니다.

```bash
npm run dev            # http://127.0.0.1:4176 (CSP + COOP/COEP)
```

<details>
<summary>Rust 빌더 API 예시</summary>

```rust
use xlsx6::{FontRegistry, Formula, RenderPageOptions, Style, WorkbookBuilder, WorkbookRenderExt};

let header = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
let mut wb = WorkbookBuilder::new("Summary")
    .header_row("A1", &["Item", "Qty", "Unit Price", "Total"], Some(&header))?
    .cell("A2", "Widget")?.cell("B2", 12.0)?.cell("C2", 24.50)?
    .cell("D2", Formula("=B2*C2"))?
    .build();
wb.recalculate_all();
let mut fonts = FontRegistry::load_system_defaults();
let pages = wb.render_workbook_pages(&mut fonts, &RenderPageOptions::default())?;
```

</details>

## npm 및 WebAssembly SDK

[`@aquilaxk/xlsx6-wasm`](web-demo/README.md)은 빌드된 `xlsx6-wasm` `cdylib`(임포트 `0`개, 익스포트 `22`개, 호스트 경로 누출 `0`건)에 무의존 ESM 모듈, TypeScript 타입 선언, 프레임워크 어댑터(`react`, `vue`, `web-component`, `webgpu`), 19/19 호스트 오피스 셸 `MessagePort` 임베드 브리지(`host-fonts-v1`, `document-change-events-v1`, `readParagraphRange`, `applyCopilotEdits`)를 묶어 배포합니다.

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from '@aquilaxk/xlsx6-wasm';

const engine = await loadXlsx6Wasm();
const session = engine.createBlankSession();

session.registerFontBytes(
  fs.readFileSync('/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf')
);
session.loadFile(fs.readFileSync('artifacts/phase4_dx.xlsx'), 'xlsx');
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '=SUM(B3:B12)' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const exported = session.exportPdf();
fs.writeFileSync('out.pdf', exported.binary);
console.log(`Rendered ${page.width}x${page.height} RGBA8 and ${exported.binary.byteLength}B PDF`);

session.destroy();
```

하위 경로 export, 호스트 임베드 `MessagePort` 연결, 폰트 브리지 사용법은 [web-demo/README.md](web-demo/README.md)에 정리해 두었습니다.

## 아키텍처

`xlsx6`는 단방향 계층 의존성을 따르는 9개 크레이트로 구성합니다. 모든 크레이트는 `#![forbid(unsafe_code)]`(`xlsx6-wasm`은 `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]`와 `unsafe` 블록 `0`건), `[lints] workspace = true`, MSRV `1.80`을 상속합니다. 공개 오류 타입 100%에 `Display + std::error::Error`를 구현하고 확장 가능한 공개 오류 열거형에 `#[non_exhaustive]`를 붙이며, `RUSTDOCFLAGS="-D warnings"`를 통과합니다.

<details>
<summary>저장소 구조</summary>

```
xlsx6/
├── crates/
│   ├── xlsx6-grid/          # 희소 64비트 비트보드, STR R-Tree, 실행 취소 저널, 서식기, 로캘 정렬
│   ├── xlsx6-formula/       # 508개 수식(6개 로캘), 동적 배열, 바이트코드 VM, 비용 최적화기, 분석 엔진
│   ├── xlsx6-ooxml/         # Fail-Closed ZIP64/DEFLATE, SWAR XML/CSV 렉서, 스트리밍 SAX, Agile 암호화
│   ├── xlsx6-edit/          # WorkbookEngine, WorkbookBuilder, 액션 버스, 피벗, 목표값 찾기, 3-way 병합, CRDT
│   ├── xlsx6-formats/       # BIFF8 .xls, OpenDocument .ods, CSV/CP949, HTML/LaTeX/SQL, LP/MILP, ETL, OLAP
│   ├── xlsx6-render/        # 순수 Rust SFNT/TTC 파서, 8x 래스터라이저, JPEG 디코더, 차트, PDF 1.7 서브셋
│   ├── xlsx6/               # 공개 파사드 크레이트, 속성/퍼즈 테스트, 1,135개 코퍼스 검증, 벤치마크
│   ├── xlsx6-cli/           # 무의존 단독 xlsx6 CLI 바이너리와 종단 간 통합 테스트
│   └── xlsx6-wasm/          # 결정론적 wasm32-unknown-unknown cdylib (임포트 0, 익스포트 22)
├── web-demo/                # @aquilaxk/xlsx6-wasm npm 패키지, 임베드 브리지, 어댑터, 스튜디오 UI, PROVENANCE.json
├── scripts/                 # 클린룸 감사, 헤드리스 차분 오라클, 시각적 일치 게이트 스크립트
├── tests/fixtures/external/ # SHA-256으로 검증한 허용 라이선스 외부 스프레드시트 픽스처 1,135개
├── artifacts/               # CLI·오라클·0-LSB 일치 검증용 샘플 통합 문서
└── .github/workflows/       # CI, 보안(Trivy/Semgrep), 회귀·시각적 일치, 릴리스·npm OIDC 배포
```

</details>

| 크레이트 | `src/` 파일 | `src/` LOC | 테스트/벤치 LOC | 주요 역할 |
|---|---:|---:|---:|---|
| `xlsx6-grid` | `51` | `24,370` | `1,628` | 3단계 64비트 희소 비트보드(`HierBitTree64`), `HierColZoneMap`, 2D STR R-Tree(`RectSpatialIndex`), `EpochCacheStore`, 델타-varint `SheetUndoJournal`, ECMA-376 숫자·날짜 서식, 조건부 서식, 자동 필터, 유니코드/CJK/한글/DIN 5007 `locale_collation` |
| `xlsx6-formula` | `75` | `55,266` | `4,458` | 6개 로캘(`en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`) 508개 동기화 함수, 동적 배열과 `#SPILL!`, 64비트 `PackedOp` 바이트코드 VM과 `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, 비용 기반 `CalcQueryOptimizer`(`CostModel` + `EXPLAIN`), `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, 통계·재무·시계열(ARIMA/STL/Kalman/HP/GARCH/FFT)·기호 대수 엔진 |
| `xlsx6-ooxml` | `31` | `17,398` | `1,113` | Fail-Closed ZIP64 + 제한 DEFLATE(`128 MiB`/`512 MiB`/`200:1`), 64비트 SWAR XML/CSV 렉서(`swar_lexer`), 저메모리 `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile 암호화(SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML 색상 변환, 양방향 피벗·차트 OOXML 코덱 |
| `xlsx6-edit` | `52` | `37,168` | `14,059` | 다중 시트 `WorkbookEngine`, `WorkbookBuilder` SDK, Undo/Redo 액션 버스와 JSON 와이어 브리지, 피벗 테이블, 자동 필터, 데이터 유효성 검사, 목표값 찾기, LCS 3-way 의미 비교·병합, 협업 CRDT 연산 |
| `xlsx6-formats` | `17` | `13,102` | `424` | BIFF8 `.xls` RPN 코덱과 OLE2 라이터, 서식 포함 OpenDocument `.ods`와 OpenFormula 코덱, RFC 4180/한글 CP949 CSV 코덱, HTML5/GFM/LaTeX/SQL 내보내기, 2단계 심플렉스 LP/MILP/L-BFGS-B 솔버, M-표현식 ETL, OLAP 큐브, Holt-Winters ETS·몬테카를로 시뮬레이션, 밀집 선형대수·FFT(`WorkbookFormatsExt`) |
| `xlsx6-render` | `17` | `13,911` | `1,002` | 순수 Rust TrueType SFNT/TTC 파서와 8배 슈퍼샘플링 해석적 래스터라이저(`ttf_engine`), BiDi/UAX #14/금칙 셰이핑(`ttf_shaping`), 베이스라인·프로그레시브(`SOF0`/`SOF2`) JPEG 디코더(`jpeg_decode`), 안티앨리어싱 벡터 캔버스와 차트 렌더러, `<picture>` 배경 타일링, 가로·세로 인쇄 페이지 분할(`sheet_renderer`), TrueType `/FontFile2` 서브셋 PDF 1.7 내보내기(`pdf_subset`, `pdf_export`), `WorkbookRenderExt` |
| `xlsx6` | `1` | `64` | `5,201` | 핵심 워크스페이스 타입을 재노출하는 공개 파사드 크레이트, `Send + Sync` API 테스트, 구문/AST 인식 축소 속성 테스트와 구조화 변이 퍼저(`proptest_and_fuzz.rs`), 1,135개 픽스처 Fail-Closed 차분 테스트, 순수 Rust `benches/engine_benchmarks.rs` |
| `xlsx6-cli` | `1` | `582` | `490` | 단독 `xlsx6` CLI 바이너리(`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) 및 종단 간 통합 테스트 |
| `xlsx6-wasm` | `3` | `2,008` | `328` | 순수 Rust `cdylib` + `rlib` WASM 엔진(`wasm32-unknown-unknown`, 임포트 `0`, 익스포트 `22`): 64 MiB 동적 스테이징 버퍼, 다중 세션 핸들, 제로카피 RGBA8 TrueType 렌더링, `host-fonts-v1` 폰트 등록(`xlsx6_register_font_bytes`), 19/19 호스트 오피스 셸 임베드 RPC |
| **워크스페이스 합계** | **`248` (테스트/벤치 포함 `296`)** | **`163,869`** | **`28,703`** | **외부 Cargo 의존성 `0`; `src/` 최대 파일 `1,423` LOC; `unsafe` `0`건; 프로덕션 `.unwrap()` `0`건** |

<details>
<summary>코퍼스 차분 검증(1,135개 픽스처) 및 시각적 일치 측정(30페이지)</summary>

- **외부 허용 라이선스 코퍼스 (`1,135 / 1,135` 무누락 Fail-Closed 검증)**: `tests/fixtures/external/MANIFEST.sha256.tsv`에 허용 라이선스 외부 코퍼스(`Apache-2.0`, `MIT OR Apache-2.0`, `BSD-3-Clause`, 출처는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 참고)의 실제 통합 문서 1,135개(`.xlsx` 701, `.xlsm` 14, `.xls` 419, `.xltx` 1)를 SHA-256으로 고정했습니다.
  - 정상 `.xlsx`/`.xlsm`/`.xltx` `684 / 684` 디코딩·재계산·왕복 직렬화 통과.
  - 정상 레거시 BIFF8 `.xls` 컨테이너 `399 / 399` 디코딩 통과.
  - 손상·XXE(`CVE-2014-3529`)·xmlbomb·ClusterFuzz·중복 ZIP·행 오버플로 `.xlsx` `26 / 26`, OLE2 암호화 `.xlsx` `6 / 6`, 손상 `.xls` `20 / 20` 모두 Fail-Closed 거부.
  - 비휘발성 수식 차분 일치율: **`121,655 / 121,655` (`100.000%`)**, 예상 밖 `#NAME?` 오류 `0`건.
- **헤드리스 참조 스프레드시트 엔진 대비 시각적 일치 (`scripts/visual_parity_calc.py`, 통합 문서 10개, 30페이지, `pages_match = 10/10`)**:
  - 전체 페이지: `exact = 92.60%`, `within16 = 95.17%`, `SSIM = 0.8947`, `MAE = 4.13`.
  - 전경 영역(비흰색 합집합): `FG exact = 26.01%`, `FG within16 = 40.05%`, `FG +/-1px (대칭) = 47.48%`, `FG MAE = 55.96`.
  - CI 강제 게이트: `--strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0`.

</details>

## 개발

```bash
# 클린룸·무의존·안전성 감사
python3 scripts/cleanroom_audit.py

# Rust 포맷, 엄격 Clippy, 엄격 Rustdoc, 테스트, 벤치마크
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --locked
cargo bench --workspace --locked

# WASM32 검사, 출처 검증, Node/WASM/임베드/0-LSB 일치 테스트, npm 패킹 검사
cargo check --workspace --target wasm32-unknown-unknown --locked
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
npm run verify:provenance
npm test
npm run pack:check
node web-demo/dev-server.mjs --check

# 헤드리스 참조 엔진 차분 오라클 및 시각적 일치 게이트
XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0
```

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)).** 무의존 `Cargo.lock` 동기화, MSRV `1.80.0` 일관성, `cleanroom_audit.py`, `rustfmt`, `clippy -D warnings`, `rustdoc -D warnings`, 멀티 OS 테스트(Linux·macOS·Windows), 커밋된 `PROVENANCE.json` 대비 결정론적 `wasm32-unknown-unknown` `cdylib` 검증, Node 24 테스트 스위트, `npm pack --dry-run`, CSP 개발 서버 자체 점검, SonarCloud LCOV 커버리지(`sonar-project.properties`)를 실행합니다.
- **보안 ([`.github/workflows/security.yml`](.github/workflows/security.yml)).** 버전이 고정된 Trivy 파일시스템·시크릿·설정 스캔(`trivy.yaml`, `CRITICAL`/`HIGH`에서 Fail-Closed)과 Rust·TypeScript·JavaScript·GitHub Actions·시크릿 대상 Semgrep SAST(`.semgrepignore`)를 실행합니다.
- **회귀 ([`.github/workflows/regression.yml`](.github/workflows/regression.yml)).** 1,135개 픽스처 SHA-256 매니페스트 검증, `XLSX6_REQUIRE_SOFFICE=1` 릴리스 코퍼스 테스트, 순수 Rust 벤치마크, 차분 재계산 오라클, 30페이지 시각적 일치 게이트를 실행합니다.
- **릴리스 ([`.github/workflows/release.yml`](.github/workflows/release.yml)).** 4개 타깃 네이티브 `xlsx6` CLI 아카이브, 결정론적 `xlsx6-wasm` 번들과 단독 `.wasm`, CycloneDX 1.5 SBOM, `SHA256SUMS.txt`, GitHub Release 자산을 만들고 npm OIDC Trusted Publishing과 Sigstore 출처 증명(`npm publish --provenance --access public`)으로 `@aquilaxk/xlsx6-wasm`을 배포합니다.
- **거버넌스.** [CONTRIBUTING.md](CONTRIBUTING.md), [CHANGELOG.md](CHANGELOG.md), [CLEANROOM_CHARTER.md](CLEANROOM_CHARTER.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)를 참고하십시오.

## 피드백

버그나 누락된 수식 동작을 찾았다면 [이슈](https://github.com/AquilaXk/xlsx6/issues)를 남겨 주세요. 질문, 아이디어, 벤치마크 공유는 [Discussions](https://github.com/AquilaXk/xlsx6/discussions)에 올려 주세요. `xlsx6`가 도움이 되었다면 스타를 눌러 주세요.

## 후원

`xlsx6`는 무료 오픈소스입니다. 후원금은 클린룸 개발과 CI 검증 유지에 쓰입니다. 후원은 [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk)에서 할 수 있습니다.

### 후원자

여러분의 이름을 기다립니다. [후원하기](https://github.com/sponsors/AquilaXk)

## 보안

취약점은 [SECURITY.md](SECURITY.md)에 적힌 방법으로 비공개 제보해 주십시오. 공개 이슈로 올리지 마십시오.

## 라이선스

`xlsx6`는 `MIT OR Apache-2.0` 듀얼 라이선스로 배포합니다. 전문은 [LICENSE](LICENSE)에 있고, 허용 라이선스 외부 테스트 픽스처의 저작권 고지는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있습니다.
