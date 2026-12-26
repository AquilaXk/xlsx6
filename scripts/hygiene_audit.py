#!/usr/bin/env python3
"""Structural provenance, Rust layout, fixture integrity, brand hygiene, and safety auditor for xlsx6."""

import hashlib
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES_DIR = ROOT / "crates"

BANNED_FINGERPRINTS = [
    r"\bironcalc\b",
    r"\bironcalc_base\b",
    r"\bexcelize\b",
    r"\bhyperformula\b",
    r"\bsheetjs\b",
    r"\bcalamine\b",
    r"\bumya_spreadsheet\b",
    r"\bapache\s+poi\b",
    r"\bopenpyxl\b",
    r"\buniver\b",
    r"\bonlyoffice\b",
    r"\bgoogle\s+sheets\b",
    r"\bconsorsoffice\b",
    r"\beasyoffice\b",
    r"GNU General Public License",
    r"Mozilla Public License",
    r"AGPL",
]

# Commercial product / external suite brand patterns enforced across README.md and crates/
BANNED_BRAND_PROSE = [
    r"Microsoft\s+Excel",
    r"\bExcel\b",
    r"\bLibreOffice\b",
    r"\bONLYOFFICE\b",
    r"\bGoogle\s+Sheets\b",
    r"\bIronCalc\b",
    r"\bexcelize\b",
    r"\bUniver\b",
    r"\bHyperFormula\b",
    r"\bSheetJS\b",
    r"\bApache\s+POI\b",
    r"\bopenpyxl\b",
    r"\bConsorsOffice\b",
    r"\bEasyOffice\b",
]

# Mandatory wire-format / protocol constants allowed in Rust sources (ECMA-376 / IANA / ODF 1.3)
WIRE_PROTOCOL_ALLOWLIST = (
    "http://schemas.microsoft.com/office/excel/2006/main",
    "application/vnd.ms-excel",
    '"ORG.LIBREOFFICE."',
    'trimmed.starts_with("LibreOffice")',
    "testEXCEL_3.xls",
    "testEXCEL_4.xls",
)

ALLOWED_DEPS = {
    "xlsx6-grid",
    "xlsx6-formula",
    "xlsx6-ooxml",
    "xlsx6-edit",
    "xlsx6-formats",
    "xlsx6-render",
    "xlsx6",
    "xlsx6-cli",
    "xlsx6-wasm",
}
ALLOWED_FIXTURE_LICENSES = {
    "MIT",
    "Apache-2.0",
    "MIT OR Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "CC0-1.0",
    "OFL-1.1",
}


def is_crate_root_target(path: pathlib.Path) -> bool:
    if path.name == "lib.rs" and path.parent.name == "src":
        return True
    if path.name == "main.rs" and path.parent.name == "src":
        return True
    if path.parent.name in {"tests", "examples", "benches"} and path.parent.parent.parent == CRATES_DIR:
        return True
    if path.parent.name == "bin" and path.parent.parent.name == "src":
        return True
    return False


def has_required_forbid_unsafe(path: pathlib.Path, text: str) -> bool:
    if "#![forbid(unsafe_code)]" in text:
        return True
    # Allow cfg_attr strictly on xlsx6-wasm crate root for wasm32 #[no_mangle] C-ABI exports (0 unsafe blocks)
    if (
        path.name == "lib.rs"
        and path.parent.name == "src"
        and path.parent.parent.name == "xlsx6-wasm"
        and '#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]' in text
    ):
        return True
    return False


def count_non_test_unwraps(text: str) -> int:
    prod_part = text.split("#[cfg(test)]", 1)[0]
    cleaned = re.sub(r"//.*", "", prod_part)
    return len(re.findall(r"\.unwrap\(\)", cleaned))


def audit_external_fixtures(issues: list[str]) -> int:
    """Verify PD-414 permissive-licensed external fixtures and SHA-256 manifest integrity."""
    ext_dir = ROOT / "tests" / "fixtures" / "external"
    manifest_path = ext_dir / "MANIFEST.sha256.tsv"
    if not ext_dir.exists():
        issues.append("tests/fixtures/external: missing permissive external fixture directory")
        return 0
    if not manifest_path.exists():
        issues.append("tests/fixtures/external/MANIFEST.sha256.tsv: missing SHA-256 provenance manifest")
        return 0

    lines = manifest_path.read_text(encoding="utf-8").splitlines()
    if (
        not lines
        or lines[0]
        != "rel_path\tsize_bytes\tsha256\tsource_repo\tlicense\tupstream_path\tupstream_commit"
    ):
        issues.append("tests/fixtures/external/MANIFEST.sha256.tsv: invalid header")
        return 0

    manifest_paths: set[pathlib.Path] = set()
    verified = 0
    for idx, line in enumerate(lines[1:], start=2):
        if not line.strip():
            continue
        cols = line.split("\t")
        if len(cols) != 7:
            issues.append(f"MANIFEST.sha256.tsv:{idx}: expected 7 TSV columns, got {len(cols)}")
            continue
        rel_path, size_str, expected_sha, source_repo, lic, _upstream, upstream_commit = cols
        if lic not in ALLOWED_FIXTURE_LICENSES:
            issues.append(f"MANIFEST.sha256.tsv:{idx}: forbidden or unknown fixture license '{lic}' for {rel_path}")
        if not source_repo.startswith("https://"):
            issues.append(f"MANIFEST.sha256.tsv:{idx}: source_repo must be an HTTPS URL for {rel_path}")
        if not re.fullmatch(r"[0-9a-f]{12,40}", upstream_commit):
            issues.append(
                f"MANIFEST.sha256.tsv:{idx}: upstream_commit must be a 12-40 char lowercase hex SHA for {rel_path}, got '{upstream_commit}'"
            )
        target = ext_dir / rel_path
        manifest_paths.add(target.resolve())
        if not target.exists():
            issues.append(f"MANIFEST.sha256.tsv:{idx}: missing file {rel_path}")
            continue
        data = target.read_bytes()
        if str(len(data)) != size_str:
            issues.append(f"MANIFEST.sha256.tsv:{idx}: size mismatch for {rel_path} (manifest={size_str}, actual={len(data)})")
            continue
        actual_sha = hashlib.sha256(data).hexdigest()
        if actual_sha != expected_sha:
            issues.append(f"MANIFEST.sha256.tsv:{idx}: SHA-256 mismatch for {rel_path}")
            continue
        verified += 1

    for disk_file in sorted(ext_dir.rglob("*")):
        if disk_file.is_file() and disk_file != manifest_path:
            if disk_file.resolve() not in manifest_paths:
                issues.append(f"tests/fixtures/external: untracked fixture not in MANIFEST.sha256.tsv: {disk_file.relative_to(ext_dir)}")

    notices = ROOT / "THIRD_PARTY_NOTICES.md"
    if not notices.exists():
        issues.append("THIRD_PARTY_NOTICES.md: missing third-party fixture license attribution")

    return verified


def strip_wire_protocol_literals(text: str) -> str:
    cleaned = text
    for literal in WIRE_PROTOCOL_ALLOWLIST:
        cleaned = cleaned.replace(literal, "")
    return cleaned


def audit_brand_cleanliness(path: pathlib.Path, text: str, rel: pathlib.Path, issues: list[str]) -> None:
    sanitized = strip_wire_protocol_literals(text)
    for pat in BANNED_BRAND_PROSE:
        if re.search(pat, sanitized, flags=re.IGNORECASE):
            issues.append(f"{rel}: forbidden commercial/external brand pattern '{pat}'")


def main() -> int:
    rs_files = sorted(CRATES_DIR.rglob("*.rs"))
    if not rs_files:
        sys.stderr.write("FAIL: no Rust source files found under crates/\n")
        return 1

    issues: list[str] = []
    total_loc = 0
    non_test_unwraps = 0

    verified_fixtures = audit_external_fixtures(issues)

    for doc_rel in [pathlib.Path("README.md"), pathlib.Path("README.ko.md")]:
        doc_path = ROOT / doc_rel
        if doc_path.is_file():
            audit_brand_cleanliness(doc_path, doc_path.read_text(encoding="utf-8"), doc_rel, issues)

    for path in rs_files:
        rel = path.relative_to(ROOT)
        if path.name == "mod.rs":
            issues.append(f"{rel}: legacy mod.rs forbidden (use Rust 2018+ <module>.rs layout)")

        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()
        total_loc += len(lines)

        if is_crate_root_target(path) and not has_required_forbid_unsafe(path, text):
            issues.append(f"{rel}: missing #![forbid(unsafe_code)] crate target attribute")

        if re.search(r"\bunsafe\s*\{", text):
            issues.append(f"{rel}: contains forbidden unsafe block")

        audit_brand_cleanliness(path, text, rel, issues)

        if "/src/" in rel.as_posix():
            uw = count_non_test_unwraps(text)
            if uw > 0:
                non_test_unwraps += uw
                issues.append(f"{rel}: contains {uw} non-test .unwrap() call(s)")

        for pat in BANNED_FINGERPRINTS:
            if re.search(pat, strip_wire_protocol_literals(text), flags=re.IGNORECASE):
                issues.append(f"{rel}: matched banned external fingerprint '{pat}'")

    for toml in sorted(ROOT.rglob("Cargo.toml")):
        rel_t = toml.relative_to(ROOT)
        if rel_t.parts and rel_t.parts[0] in {"target", ".git", "node_modules"}:
            continue
        t_text = toml.read_text(encoding="utf-8")
        allowed_for_toml = ALLOWED_DEPS | ({"libfuzzer-sys"} if rel_t.as_posix() == "fuzz/Cargo.toml" else set())
        for pat in BANNED_FINGERPRINTS:
            if re.search(pat, t_text, flags=re.IGNORECASE):
                issues.append(f"{rel_t}: external dependency taint '{pat}'")
        in_deps = False
        for raw_line in t_text.splitlines():
            line = raw_line.strip()
            if line.startswith("[") and line.endswith("]"):
                in_deps = line in {
                    "[dependencies]",
                    "[dev-dependencies]",
                    "[build-dependencies]",
                    "[workspace.dependencies]",
                }
                continue
            if in_deps and "=" in line and not line.startswith("#"):
                dep_key = line.split("=", 1)[0].strip().split(".")[0].strip()
                if dep_key not in allowed_for_toml:
                    issues.append(f"{rel_t}: external crate dependency '{dep_key}' forbidden")

    if issues:
        sys.stderr.write(f"HYGIENE AUDIT FAILED ({len(issues)} issues):\n")
        for item in issues[:50]:
            sys.stderr.write(f"  - {item}\n")
        if len(issues) > 50:
            sys.stderr.write(f"  ... and {len(issues) - 50} more\n")
        return 1

    print(
        f"HYGIENE AUDIT PASS: {len(rs_files)} Rust files ({total_loc} LOC), "
        f"0 legacy mod.rs, 0 external deps, {verified_fixtures} SHA-256 verified permissive fixtures, "
        f"{non_test_unwraps} non-test .unwrap(), 0 external fingerprints, 0 unsafe blocks."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
