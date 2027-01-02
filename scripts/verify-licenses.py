#!/usr/bin/env python3
"""Verify open-source license compliance, SHA-256 sync, isolation boundaries, and release bundles."""

from __future__ import annotations

import argparse
import ast
import subprocess
import sys
import zipfile
from pathlib import Path
from typing import List, Tuple

ROOT = Path(__file__).resolve().parent.parent

REQUIRED_LICENSES = [
    "libass-ISC.txt",
    "harfbuzz-MIT.txt",
    "freetype-FTL.txt",
    "fribidi-LGPL-2.1.txt",
    "libpng-LICENSE.txt",
    "zlib-LICENSE.txt",
]

ISOLATED_MANIFESTS = [
    ROOT / "crates" / "twinsub-core" / "Cargo.toml",
    ROOT / "crates" / "twinsub-mkv" / "Cargo.toml",
    ROOT / "crates" / "twinsub-render-client" / "Cargo.toml",
    ROOT / "crates" / "twinsub-app" / "Cargo.toml",
    ROOT / "crates" / "twinsub-cli" / "Cargo.toml",
    ROOT / "apps" / "desktop" / "src-tauri" / "Cargo.toml",
    ROOT / "apps" / "exp-gpui" / "Cargo.toml",
]

FORBIDDEN_NATIVE_DEPS = [
    "twinsub-render-worker",
    "libass",
    "libass-sys",
    "harfbuzz-sys",
    "freetype-sys",
    "fribidi-sys",
]


def load_pinned_packages(build_script: Path) -> List[Tuple[str, str, str]]:
    tree = ast.parse(build_script.read_text(encoding="utf-8"))
    for node in tree.body:
        if isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name) and target.id == "PACKAGES":
                    data = ast.literal_eval(node.value)
                    return [(p["name"], p["version"], p["sha256"]) for p in data]
    raise RuntimeError(f"Could not locate PACKAGES list in {build_script}")


def check_repo_compliance() -> List[str]:
    errors: List[str] = []

    root_license = ROOT / "LICENSE"
    if not root_license.is_file() or root_license.stat().st_size < 200:
        errors.append("Root LICENSE file missing or unexpectedly small.")

    notices = ROOT / "docs" / "THIRD-PARTY-NOTICES.md"
    if not notices.is_file():
        errors.append("docs/THIRD-PARTY-NOTICES.md is missing.")
        return errors
    notices_text = notices.read_text(encoding="utf-8")

    licenses_dir = ROOT / "LICENSES"
    for fname in REQUIRED_LICENSES:
        fpath = licenses_dir / fname
        if not fpath.is_file() or fpath.stat().st_size < 200:
            errors.append(f"Required license file missing or too small: LICENSES/{fname}")
        if fname not in notices_text:
            errors.append(f"LICENSES/{fname} is not indexed in docs/THIRD-PARTY-NOTICES.md")

    packages = load_pinned_packages(ROOT / "scripts" / "build-libass.py")
    for name, version, sha256 in packages:
        if version not in notices_text:
            errors.append(f"Version '{version}' for {name} missing from docs/THIRD-PARTY-NOTICES.md")
        if sha256 not in notices_text:
            errors.append(f"SHA-256 '{sha256}' for {name} missing from docs/THIRD-PARTY-NOTICES.md")

    # Ensure copyrighted testsubs/ is never tracked by Git.
    try:
        res = subprocess.run(
            ["git", "ls-files", "testsubs"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0 and res.stdout.strip():
            errors.append(
                f"CRITICAL: Copyrighted files under testsubs/ are tracked in git:\n{res.stdout.strip()}"
            )
    except FileNotFoundError:
        pass

    # Ensure pure-Rust crates and desktop host never directly link worker or native subtitle libraries.
    for manifest in ISOLATED_MANIFESTS:
        if not manifest.is_file():
            errors.append(f"Expected Cargo manifest missing: {manifest.relative_to(ROOT)}")
            continue
        text = manifest.read_text(encoding="utf-8")
        for line in text.splitlines():
            stripped = line.strip()
            if not stripped or stripped.startswith("#"):
                continue
            key = stripped.split("=", 1)[0].strip().strip('"').strip("'")
            if key in FORBIDDEN_NATIVE_DEPS:
                errors.append(
                    f"Isolation violation in {manifest.relative_to(ROOT)}: forbidden direct dep '{key}'"
                )

    return errors


def verify_bundle(bundle_path: Path) -> List[str]:
    errors: List[str] = []
    if not bundle_path.exists():
        return [f"Bundle path does not exist: {bundle_path}"]

    if bundle_path.is_file() and bundle_path.suffix.lower() == ".zip":
        with zipfile.ZipFile(bundle_path, "r") as zf:
            names = [n.replace("\\", "/") for n in zf.namelist()]
    elif bundle_path.is_dir():
        names = [p.relative_to(bundle_path).as_posix() for p in bundle_path.rglob("*") if p.is_file()]
    else:
        return [f"Unsupported bundle path (expected directory or .zip): {bundle_path}"]

    has_notices = any(n.endswith("THIRD-PARTY-NOTICES.md") for n in names)
    has_license = any(n.split("/")[-1] == "LICENSE" for n in names)
    has_worker = any(
        n.split("/")[-1] in ("twinsub-render-worker.exe", "twinsub-render-worker") for n in names
    )
    if not has_notices:
        errors.append(f"Bundle missing THIRD-PARTY-NOTICES.md: {bundle_path}")
    if not has_license:
        errors.append(f"Bundle missing root LICENSE: {bundle_path}")
    if not has_worker:
        errors.append(f"Bundle missing twinsub-render-worker binary: {bundle_path}")
    for fname in REQUIRED_LICENSES:
        if not any(n.endswith(f"LICENSES/{fname}") for n in names):
            errors.append(f"Bundle missing LICENSES/{fname}: {bundle_path}")

    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify TwinSub v2 license compliance & isolation.")
    parser.add_argument(
        "--verify-bundle",
        type=Path,
        default=None,
        help="Optional packaged directory or .zip archive to verify",
    )
    args = parser.parse_args()

    errors = check_repo_compliance()
    if args.verify_bundle is not None:
        errors.extend(verify_bundle(args.verify_bundle))

    if errors:
        print("[FAIL] License / compliance verification failed:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    if args.verify_bundle is not None:
        print(f"[OK] Repo compliance and bundle '{args.verify_bundle}' verified.")
    else:
        print("[OK] Repo license compliance, SHA-256 sync, git safety, and crate isolation verified.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
