<p align="center">
  <img src="assets/xlsx6-logo.svg" width="80" alt="xlsx6">
</p>

<h1 align="center">xlsx6</h1>

<p align="center">
  네이티브 바이너리와 WebAssembly를 모두 지원하는 무의존 순수 Rust 스프레드시트 계산·편집·코덱·TrueType 렌더링 엔진입니다.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/xlsx6?include_prereleases&style=flat-square"></a>
  <a href="https://crates.io/crates/xlsx6"><img alt="crates.io" src="https://img.shields.io/crates/v/xlsx6?style=flat-square"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#빠른-시작"><b>빠른 시작</b></a> ·
  <a href="#api-및-cli"><b>API 및 CLI</b></a> ·
  <a href="#벤치마크-및-시각적-일치"><b>벤치마크</b></a> ·
  <a href="#아키텍처"><b>아키텍처</b></a> ·
  <a href="#문서"><b>문서</b></a> ·
  <a href="README.md">English</a> | <b>한국어</b>
</p>

`xlsx6`는 9개 크레이트로 나눈 `#![forbid(unsafe_code)]`, 외부 Cargo 의존성 0개의 순수 Rust 스프레드시트 엔진입니다. Rust 크레이트(`xlsx6`), 단독 네이티브 CLI(`xlsx6`), 로컬 `wasm32-unknown-unknown` 스튜디오 및 호스트 임베드 브리지(`web-demo/`)를 함께 제공합니다.

## 주요 기능

- **외부 Cargo 의존성 0개, 100% 안전 Rust.** `Cargo.lock`에는 워크스페이스 9개 크레이트만 들어 있습니다(`0` 서드파티 크레이트). 워크스페이스 전체에서 `unsafe` 블록 `0`건, 비테스트 `.unwrap()` `0`건, 레거시 `mod.rs` `0`건, `src/` 파일 단위 `#![allow(clippy::...)]` 억제 `0`건을 강제합니다.
- **6개 로캘 508개 스프레드시트 함수.** `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES` 함수명 동기화, 동적 배열과 `#SPILL!`, 64비트 패킹 바이트코드 VM과 더티 비트보드 전파, `RobinHoodLookupIndex`, 비용 기반 쿼리 최적화기(`EXPLAIN`), 행렬·SVD·`GROUPBY`·`PIVOTBY`, 통계·재무·시계열·기호 대수 엔진을 내장합니다.
- **다중 포맷 코덱과 분석 엔진.** ECMA-376 OOXML(`.xlsx`/`.xlsm`/`.xltx`), 레거시 BIFF8(`.xls`), OpenDocument(`.ods`/OpenFormula), RFC 4180 및 한글 CP949 CSV, HTML5/GFM/LaTeX/SQL, MS-OFFCRYPTO Agile 암호화(SHA-256/512, HMAC, FIPS-197 AES-CBC), 피벗 테이블, 자동 필터, 데이터 유효성 검사, 목표값 찾기, LP/MILP/L-BFGS-B 최적화, ETL, OLAP 큐브, 협업 CRDT 연산을 지원합니다.
- **순수 Rust TrueType 렌더링과 PNG·SVG·PDF 1.7 통합 `PageScene` IR.** 자체 SFNT/TTC 파서, 8배 슈퍼샘플링 해석적 래스터라이저, 번들 OFL 1.1 호환 폰트(`assets/fonts/Carlito-*.ttf`) 및 Linux·macOS·Windows 자동 탐색, 레이아웃 파이프라인에 직접 연결한 OpenType GSUB/GPOS 커닝·BiDi/UAX #14/금칙 셰이핑, DrawingML 앵커 이미지·도형·텍스트 상자, 베이스라인·프로그레시브(`SOF0`/`SOF2`) JPEG 디코더, 18종 차트와 스파크라인을 PNG·SVG·바이트 결정론적 TrueType `/FontFile2` 서브셋 PDF 1.7에서 동일한 `PageScene` IR로 출력합니다.
- **비신뢰 입력 Fail-Closed 보안 및 심층 코퍼스 검증.** ZIP64 엔트리 수, 압축 해제 크기 상한(엔트리당 `128 MiB`, 아카이브당 `512 MiB`), 압축률 상한(`200:1`), 경로 탈출 및 중복 엔트리 차단, XML 중첩 깊이 제한, `<!DOCTYPE`/`<!ENTITY` XXE 차단을 적용합니다. **업스트림 커밋을 고정한 실제 외부 픽스처 1,154개**(`684/684` OOXML `compare_ooxml_packages` + `compare_preserved_parts(true)` 전체 셀 `1,664,692`개 왕복 불일치 `0`건, `399/399` BIFF8 `.xls` 디코딩·왕복, `12`개 `.ods`, `7`개 `.csv`, `52/52` 손상·암호화 거부)를 Fail-Closed로 검증했고, 실제 재계산 수식 **121,529 / 121,542 (`99.989%`)** 일치(불일치 `13`건, `eval_err_mismatches` `0`건, CI 무드리프트·단조 래칫 강제)를 [docs/FORMULA_PARITY_LEDGER.md](docs/FORMULA_PARITY_LEDGER.md)에 투명하게 공개하며 시드 `28`개를 갖춘 격리 `fuzz/` libFuzzer 타깃 `7`종을 제공합니다.
- **결정론적 WebAssembly 런타임 및 로컬 스튜디오 (`web-demo/`).** 임포트 `0`개·익스포트 `23`개 `wasm32-unknown-unknown` `cdylib`(`64 MiB` 스테이징 버퍼, `--remap-path-prefix`, SHA-256 `PROVENANCE.json`), `createSample()` 다중 시트 샘플, React·Vue·Web Component·WebGPU 어댑터, `host-fonts-v1` 포함 19/19 호스트 오피스 셸 `MessagePort` 임베드 RPC를 제공하며 네이티브 CLI PNG와 브라우저 WASM RGBA8 사이의 **100.000% `0-LSB`** 일치를 검증했습니다.

## 지원 포맷 및 출력

| 포맷 / 출력 | 읽기 | 쓰기 | 렌더링 | 비고 / 표준 |
| :--- | :---: | :---: | :---: | :--- |
| **OOXML** (`.xlsx`, `.xlsm`, `.xltx`) | 예 | 예 | 예 | ECMA-376 SpreadsheetML, ZIP64/OPC, 미인식 파트 보존, 스트리밍 SAX, Agile 암호화 |
| **BIFF8** (`.xls`) | 예 | 예 | 예 | 순수 Rust OLE2 복합 바이너리 컨테이너 및 BIFF8 RPN 수식 코덱 |
| **OpenDocument** (`.ods`) | 예 | 예 | 예 | 서식과 수식을 포함한 ODF 1.3 스프레드시트 및 OpenFormula 직렬화 |
| **CSV / TSV** (`.csv`) | 예 | 예 | 예 | RFC 4180 UTF-8 및 한글 CP949 인코딩·디코딩 |
| **PNG** (`.png`) | 예 | 예 | 예 | 8배 슈퍼샘플링 순수 Rust TrueType 래스터라이저, 차트, 조건부 서식, `render-diff` |
| **SVG** (`.svg`) | — | 예 | 예 | 눈금선·머리글·클리핑을 포함한 인쇄 페이지 SVG 출력(`export-svg`) |
| **PDF 1.7** (`.pdf`) | — | 예 | 예 | TrueType `/FontFile2` 서브셋 및 `/ToUnicode` CMap 내장 바이트 결정론적 벡터 PDF 1.7 |
| **HTML5 / Markdown / LaTeX / SQL** | — | 예 | — | 서식 포함 HTML5 표, GFM Markdown, LaTeX tabular, SQL `INSERT` 출력 |

## 빠른 시작

네이티브 크레이트와 CLI에는 Rust `1.80+`, 로컬 `web-demo/` 스튜디오와 임베드 검증에는 Node.js `24+`가 필요합니다.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/xlsx6.git
cd xlsx6
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# 다중 시트 샘플 생성, 검증, 수식 평가, PNG/SVG/PDF 출력, 벤치마크
./target/release/xlsx6 init-sample -o sample.xlsx
./target/release/xlsx6 validate sample.xlsx --json
./target/release/xlsx6 eval sample.xlsx --cell "Q4_Summary!C6" --out roundtrip.xlsx
./target/release/xlsx6 render sample.xlsx --out-dir ./out_png --dpi 96
./target/release/xlsx6 export-svg sample.xlsx --out-dir ./out_svg --gridlines
./target/release/xlsx6 pdf sample.xlsx --out ./sample.pdf
./target/release/xlsx6 explain-plan sample.xlsx --json
./target/release/xlsx6 bench --rows 5000 --json
```

### Rust 라이브러리 및 로컬 스튜디오

Rust 프로젝트의 `Cargo.toml`에 `xlsx6`를 추가합니다(`formats`, `render` 선택 피처가 기본 활성화되어 있으며 `default-features = false`로 핵심 그리드·수식·OOXML·편집기만 경량 빌드할 수 있습니다).

```toml
[dependencies]
xlsx6 = "0.3"
# 레거시 포맷·TrueType 렌더러 없이 핵심 엔진만 사용하는 경우:
# xlsx6 = { version = "0.3", default-features = false }
```

포함된 실행 예제 4종:

```bash
cargo run --release --locked -p xlsx6 --example quickstart_financial_model
cargo run --release --locked -p xlsx6 --example ooxml_roundtrip_and_diff
cargo run --release --locked -p xlsx6 --example render_png_svg_pdf
cargo run --release --locked -p xlsx6 --example formats_ods_csv_xls
```

저장소에서 CSP 강화 로컬 WebAssembly 스튜디오를 실행하려면 아래 명령을 씁니다.

```bash
npm run dev            # http://127.0.0.1:4176 (CSP + COOP/COEP)
```

## API 및 CLI

### Rust 파사드 크레이트 (`xlsx6`)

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

### 로컬 WebAssembly 스튜디오 및 임베드 브리지 (`web-demo/`)

[`web-demo/`](web-demo/README.md)는 빌드된 `xlsx6-wasm` `cdylib`(임포트 `0`개, 익스포트 `23`개, 호스트 경로 누출 `0`건)에 9개 비공개 순수 ESM/에셋 export, TypeScript 타입 선언, 프레임워크 어댑터(`react`, `vue`, `web-component`, `webgpu`), 19/19 호스트 오피스 셸 `MessagePort` 임베드 브리지(`host-fonts-v1`, `document-change-events-v1`, `readParagraphRange`, `applyCopilotEdits`)를 묶어 제공합니다.

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from './web-demo/dist/index.js';

const engine = await loadXlsx6Wasm();
const session = engine.createSample();

session.registerFontBytes(fs.readFileSync('assets/fonts/Carlito-Regular.ttf'));
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '2420' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const exported = session.exportPdf();
fs.writeFileSync('out.pdf', exported.binary);
console.log(`Rendered ${page.width}x${page.height} RGBA8 and ${exported.binary.byteLength}B PDF`);

session.destroy();
```

<details>
<summary>CLI 하위 명령 12종 및 로컬 WebAssembly 스튜디오 export 9종</summary>

| CLI 하위 명령 | 용도 |
| :--- | :--- |
| `xlsx6 init-sample -o <out.xlsx>` | 수식·서식·테두리·차트·조건부 서식이 담긴 다중 시트 샘플 통합 문서 생성 |
| `xlsx6 validate <in.xlsx> [--json]` | OOXML 구조, 수식 진단, 평가 오류 Fail-Closed 검증(실패 시 종료 코드 `2`) |
| `xlsx6 eval <in.xlsx> [--set [Sheet!]A1=VAL ...] [--cell Ref] [--out out.xlsx]` | 선택적 셀·수식 편집, 의존성 DAG 전체 재계산, 셀 조회, `.xlsx`/`.xlsm` 저장 |
| `xlsx6 inspect <in.xlsx>` | 시트·셀·병합·조건부 서식·범위·차트·진단 정보 출력 |
| `xlsx6 render <in.xlsx> --out-dir <dir>` | 인쇄 페이지를 안티앨리어싱 TrueType PNG로 렌더링(`--dpi`, `--sheet`, `--font`, `--strict-font`) |
| `xlsx6 export-svg <in.xlsx> (--out-dir <dir> \| -o <file.svg>)` | 워크시트 인쇄 페이지를 단독 SVG 파일로 출력 |
| `xlsx6 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]` | 순수 Rust PNG 픽셀 비교 JSON 출력(`mismatch_percent`, `mae`, `rmse`, `psnr`, `ssim_approx`, 임계값 초과 시 종료 코드 `2`) |
| `xlsx6 pdf <in.xlsx> --out <out.pdf>` | TrueType `/FontFile2` 서브셋 내장 바이트 결정론적 PDF 1.7 출력 |
| `xlsx6 diff-calc <a.xlsx> <b.xlsx>` | 두 `.xlsx` 파일의 구조 및 계산값 비교 |
| `xlsx6 verify-corpus [--manifest <tsv>]` | SHA-256 픽스처 매니페스트 및 수식 차분 일치 검증 |
| `xlsx6 explain-plan <in.xlsx> [--json]` | 비용 기반 수식 쿼리 최적화기 실행 계획 조회 |
| `xlsx6 bench [--rows 5000] [--json]` | 재계산 및 OOXML 코덱 마이크로 벤치마크(텍스트 또는 JSON) |

- **로컬 WebAssembly 모듈 export (`web-demo/package.json`):** `.`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/web-component`, `./adapters/webgpu`, `./wasm`, `./provenance`.

</details>

## 벤치마크 및 시각적 일치

전체 측정 표와 검증 방법은 [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md)와 [docs/FEATURE_COVERAGE_MATRIX.md](docs/FEATURE_COVERAGE_MATRIX.md)에 정리했습니다.

| 검증 스위트 | 검증 결과 | 강제 게이트 |
| :--- | :--- | :--- |
| **외부 허용 라이선스 코퍼스 (`1,154`개 고정 픽스처)** | `.xlsx`/`.xlsm`/`.xltx` **684/684** `compare_ooxml_packages` + `compare_preserved_parts(true)` 전체 왕복(`1,664,692`셀, 불일치 `0`), `.xls` **399/399**(`477,548`셀, `71,060`수식), `.ods` **12** + `.csv` **7**, 손상·암호화 **52/52** Fail-Closed; 실제 평가 수식 일치 **121,529 / 121,542 (`99.989%`)** (불일치 `13`건, `eval_err_mismatches` `0`건, [수식 일치 원장](docs/FORMULA_PARITY_LEDGER.md)) | `>= 99.95%` 일치, 전체 `121,708`건 완전 분할(`Err` 누락 `0`건), `docs/FORMULA_PARITY_LEDGER.json` 무드리프트·단조 래칫, 예기치 않은 `#NAME?` `0`건 |
| **헤드리스 참조 엔진 시각적 일치 (`47`개 문서, `119`페이지)** | **Linux CI 강제 기준**: `pages = 47/47`, `within16 = 95.41%`, `SSIM = 0.9091`, `fg_w16 = 25.43%`, `fg_±1px = 37.98%`, `Ink IoU = 40.99%` (`IoU±1 = 63.34%`), `min_page_ssim = 0.6530`. **macOS 로컬 기준**: `pages = 47/47`, `within16 = 95.47%`, `SSIM = 0.9120`, `fg_w16 = 28.59%`, `fg_±1px = 41.29%`, `Ink IoU = 47.02%` (`IoU±1 = 69.30%`), `min_page_ssim = 0.6847` ([품질 큐](docs/QUALITY_QUEUE.md)) | `regression.yml`: `--strict-pages`(`47/47`), `>= 100`페이지, `SSIM >= 0.895`, `w16 >= 94%`, `fg_w16 >= 20%`, `Ink IoU >= 35%`, 페이지·문서별 래칫(`max_ssim_drop <= 0.025`, `max_fg/iou_drop <= 4.0pp`), 단조 `--write-baseline` 가드 |
| **3계층 외부 재열기·편집 후 검증 오라클** | 저장 `.xlsx`/`.xlsm` **18 / 18** (`4` `.xlsm`, `xlsx6 eval --set` 편집 후 검증 `6/6`): 페이지 수 `100%` 일치, `pdftotext` 보존 토큰 재현율 평균 `96.92%`, 편집 마커·수식 `100%` 반영 및 `vbaProject.bin` 바이트 일치, 평균 `SSIM = 0.9824`, 평균 `Ink IoU = 88.04%` | `regression.yml`의 `scripts/verify_lo_reopen.py` (`text_recall >= 70%`, `SSIM >= 0.88`, `Ink IoU >= 35%`, 페이지·편집 후 `100%` 일치) |
| **네이티브 CLI PNG == 브라우저 WASM RGBA8** | **`100.000%` `0-LSB`** (전체 RGBA8 프레임버퍼 차이 `0`바이트) | `npm test` 강제 검증 |
| **자체 왕복·커버리지·SemVer·벤치 래칫** | `render-diff`: **`0.0000%`** (`SSIM = 1.000000`); `pdf` × 2 바이트 일치; 공개 API 축소(`4,027` 항목); `bench --rows 5000`(워밍업+5회 중앙값): 재계산 `~0.18–0.93 ms`, 가속 `419.13x` | `ci.yml` 강제(`<= 2.0%`, 라인 커버리지 `>= 55%`, 비우회 `run_semver_checks.sh`, `<= 2.0x` 벤치 래칫) |

## 아키텍처

`xlsx6`는 단방향 계층 의존성을 따르는 9개 크레이트로 구성합니다. 모든 크레이트는 `#![forbid(unsafe_code)]`(`xlsx6-wasm`은 `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]`와 `unsafe` 블록 `0`건), `[lints] workspace = true`, MSRV `1.80`을 상속합니다. 공개 오류 타입 100%에 `Display + std::error::Error`를 구현하고 확장 가능한 공개 오류 열거형에 `#[non_exhaustive]`를 붙이며, `RUSTDOCFLAGS="-D warnings"`를 통과합니다.

<details>
<summary>저장소 구조 및 크레이트 역할</summary>

```
xlsx6/
├── assets/                  # 커스텀 SVG 로고 및 번들 OFL 1.1 Carlito TrueType 폰트
├── crates/
│   ├── xlsx6-grid/          # 희소 64비트 비트보드, STR R-Tree, 실행 취소 저널, 서식기, 로캘 정렬
│   ├── xlsx6-formula/       # 508개 수식(6개 로캘), 동적 배열, 바이트코드 VM, 비용 최적화기, 분석 엔진
│   ├── xlsx6-ooxml/         # Fail-Closed ZIP64/DEFLATE, SWAR XML/CSV 렉서, 스트리밍 SAX, Agile 암호화
│   ├── xlsx6-edit/          # WorkbookEngine, WorkbookBuilder, 액션 버스, 피벗, 목표값 찾기, 3-way 병합, CRDT
│   ├── xlsx6-formats/       # BIFF8 .xls, OpenDocument .ods, CSV/CP949, HTML/LaTeX/SQL, LP/MILP, ETL, OLAP
│   ├── xlsx6-render/        # 순수 Rust SFNT/TTC 파서, 8x 래스터라이저, JPEG 디코더, 차트, SVG, PDF 1.7 서브셋
│   ├── xlsx6/               # 공개 파사드 크레이트, 독테스트, 속성/퍼즈 테스트, 1,154개 코퍼스 검증, 벤치마크
│   ├── xlsx6-cli/           # 무의존 단독 xlsx6 CLI 바이너리(12종 하위 명령)와 통합 테스트
│   └── xlsx6-wasm/          # 결정론적 wasm32-unknown-unknown cdylib (임포트 0, 익스포트 23)
├── docs/                    # 아키텍처 명세, 픽셀 일치 보고서, 정책 결정 기록
├── web-demo/                # 로컬 WebAssembly 스튜디오(비공개 export 9개), 임베드 브리지, 어댑터, 스튜디오 UI, PROVENANCE.json
├── scripts/                 # build_all.sh, hygiene_audit.py, oracle_verify.py, visual_parity_calc.py
├── tests/fixtures/external/ # SHA-256으로 검증한 허용 라이선스 외부 스프레드시트 픽스처 1,154개
├── artifacts/               # CLI·오라클·0-LSB 일치 검증용 샘플 통합 문서
└── .github/workflows/       # SHA 고정 CI, 보안(Trivy/Semgrep), 회귀·시각적 일치, GitHub 릴리스
```

| 크레이트 | 주요 역할 |
| :--- | :--- |
| `xlsx6-grid` | 3단계 64비트 희소 비트보드(`HierBitTree64`), `HierColZoneMap`, 2D STR R-Tree(`RectSpatialIndex`), `EpochCacheStore`, 델타-varint `SheetUndoJournal`, ECMA-376 숫자·날짜 서식, 조건부 서식, 자동 필터, 유니코드/CJK/한글/DIN 5007 `locale_collation` |
| `xlsx6-formula` | 6개 로캘 508개 동기화 함수, 동적 배열과 `#SPILL!`, 64비트 `PackedOp` 바이트코드 VM과 `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, 비용 기반 `CalcQueryOptimizer`, `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, 통계·재무·시계열(ARIMA/STL/Kalman/HP/GARCH/FFT)·기호 대수 엔진 |
| `xlsx6-ooxml` | Fail-Closed ZIP64 + 제한 DEFLATE(`128 MiB`/`512 MiB`/`200:1`), 64비트 SWAR XML/CSV 렉서, 저메모리 `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile 암호화(SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML 색상 변환, 양방향 피벗·차트 OOXML 코덱 |
| `xlsx6-edit` | 다중 시트 `WorkbookEngine`, `WorkbookBuilder` SDK, Undo/Redo 액션 버스와 JSON 와이어 브리지, 피벗 테이블, 자동 필터, 데이터 유효성 검사, 목표값 찾기, LCS 3-way 의미 비교·병합, 협업 CRDT 연산 |
| `xlsx6-formats` | BIFF8 `.xls` RPN 코덱과 OLE2 라이터, 서식 포함 OpenDocument `.ods`와 OpenFormula 코덱, RFC 4180/한글 CP949 CSV 코덱, HTML5/GFM/LaTeX/SQL 내보내기, 2단계 심플렉스 LP/MILP/L-BFGS-B 솔버, M-표현식 ETL, OLAP 큐브, Holt-Winters ETS·몬테카를로 시뮬레이션, 밀집 선형대수 |
| `xlsx6-render` | 순수 Rust TrueType SFNT/TTC 파서와 8배 슈퍼샘플링 해석적 래스터라이저, 번들 OFL Carlito + Linux·macOS·Windows 폰트 탐색, BiDi/UAX #14/금칙 셰이핑, 베이스라인·프로그레시브 JPEG 디코더, 안티앨리어싱 벡터 캔버스·차트, SVG 번들, 인쇄 페이지 분할, TrueType `/FontFile2` 서브셋 PDF 1.7 내보내기 |
| `xlsx6` | 실행 가능한 독테스트, `Send + Sync` API 테스트, AST 인식 속성 테스트와 변이 퍼저, 1,154개 픽스처 Fail-Closed 차분 테스트, 순수 Rust 벤치마크를 포함한 공개 파사드 크레이트 |
| `xlsx6-cli` | 12종 하위 명령을 지원하는 단독 `xlsx6` CLI 바이너리 및 종단 간 통합 테스트 |
| `xlsx6-wasm` | 순수 Rust `cdylib` + `rlib` WASM 엔진(임포트 `0`, 익스포트 `23`): 64 MiB 동적 스테이징 버퍼, 다중 세션 핸들, `createSample()`, 제로카피 RGBA8 렌더링, `host-fonts-v1`, 19/19 호스트 오피스 셸 임베드 RPC |

</details>

## 개발

전체 로컬 빌드와 검증은 한 번에 실행할 수 있습니다.

```bash
./scripts/build_all.sh
```

개별 게이트 명령:

```bash
# 구조 위생·무의존·안전성 감사
python3 scripts/hygiene_audit.py

# Rust 포맷, 엄격 Clippy, 엄격 Rustdoc, 전체 타깃 테스트, 독테스트, 벤치마크
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --all-targets --locked
cargo test --workspace --doc --locked
cargo bench --workspace --locked

# WASM32 검사, 출처 검증, Node/WASM/임베드/0-LSB 일치 테스트, 개발 서버 자체 점검
cargo check --workspace --target wasm32-unknown-unknown --locked
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
npm run verify:provenance
npm test
node web-demo/dev-server.mjs --check

# 헤드리스 참조 엔진 차분 오라클 및 시각적 일치 게이트
XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --baseline docs/visual-baseline.json --strict-pages --min-pages 100 --min-ssim 0.895 --min-w16 94.0 --min-fg-w16 20.0 --min-fg-w16-1px 32.0 --min-ink-iou 35.0 --min-page-ssim 0.65 --min-wb-ssim 0.75
python3 scripts/verify_lo_reopen.py --cli ./target/release/xlsx6 --out-json target/lo_reopen_report.json
```

## 문서

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — 계층형 워크스페이스 명세, 보안 상한, 품질 게이트
- [docs/FEATURE_COVERAGE_MATRIX.md](docs/FEATURE_COVERAGE_MATRIX.md) — 자동화 테스트로 검증하는 기능 × 샘플 커버리지 매트릭스
- [docs/FORMULA_PARITY_LEDGER.md](docs/FORMULA_PARITY_LEDGER.md) — 수식 평가·명시적 제외·불일치 전체 투명 원장 ([JSON](docs/FORMULA_PARITY_LEDGER.json))
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — 1,154개 코퍼스 차분, Linux CI·macOS 119페이지 시각적 일치 래칫, 3계층 재열기 오라클, 0-LSB 벤치마크
- [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md) — 최하위 문서 시각 품질 큐 및 전경 지표 역설 분석
- [docs/policy-decisions.md](docs/policy-decisions.md) — 핵심 아키텍처·폰트·CI·패키징 정책 결정 기록
- [web-demo/README.md](web-demo/README.md) — 로컬 WebAssembly 스튜디오(`xlsx6-web-demo`), 9개 모듈 export, 임베드 브리지 안내
- [CHANGELOG.md](CHANGELOG.md) — 릴리스 변경 이력
- [CONTRIBUTING.md](CONTRIBUTING.md) — 기여 절차 및 로컬 검증 체크리스트
- [SECURITY.md](SECURITY.md) — 보안 강화 범위 및 비공개 취약점 제보 절차
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — 번들 OFL 1.1 폰트 및 허용 라이선스 외부 픽스처 고지

## 피드백

버그나 누락된 수식 동작을 찾았다면 [이슈](https://github.com/AquilaXk/xlsx6/issues/new/choose)를 남겨 주세요. 질문, 아이디어, 벤치마크 공유는 [Discussions](https://github.com/AquilaXk/xlsx6/discussions)에 올려 주세요. `xlsx6`가 도움이 되었다면 스타를 눌러 주세요.

## 후원

`xlsx6`는 무료 오픈소스입니다. 후원금은 엔진 개발과 CI 검증 유지에 쓰입니다. 후원은 [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk)에서 할 수 있습니다.

### 후원자

여러분의 이름을 기다립니다. [후원하기](https://github.com/sponsors/AquilaXk)

## 보안

취약점은 [SECURITY.md](SECURITY.md)에 적힌 방법으로 비공개 제보해 주십시오. 공개 이슈로 올리지 마십시오.

## 라이선스

`xlsx6`는 `MIT OR Apache-2.0` 듀얼 라이선스로 배포합니다. 전문은 [LICENSE](LICENSE)에 있고, 번들 OFL 폰트와 허용 라이선스 외부 테스트 픽스처의 저작권 고지는 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있습니다.
