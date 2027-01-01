#!/usr/bin/env python3
"""Stage Tauri sidecar binaries, build Windows portable ZIPs, and emit SHA256SUMS.txt."""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import stat
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINARIES_DIR = ROOT / "apps" / "desktop" / "src-tauri" / "binaries"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def make_executable(path: Path) -> None:
    if os.name != "nt":
        mode = path.stat().st_mode
        path.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def cmd_stage_sidecar(args: argparse.Namespace) -> int:
    BINARIES_DIR.mkdir(parents=True, exist_ok=True)
    if args.universal:
        if not args.arm64_worker or not args.x86_64_worker:
            print("[err] --universal requires --arm64-worker and --x86_64-worker", file=sys.stderr)
            return 1
        arm64_out = BINARIES_DIR / "twinsub-render-worker-aarch64-apple-darwin"
        x86_64_out = BINARIES_DIR / "twinsub-render-worker-x86_64-apple-darwin"
        shutil.copy2(args.arm64_worker, arm64_out)
        shutil.copy2(args.x86_64_worker, x86_64_out)
        make_executable(arm64_out)
        make_executable(x86_64_out)
        out_path = BINARIES_DIR / "twinsub-render-worker-universal-apple-darwin"
        subprocess.run(
            ["lipo", "-create", str(args.arm64_worker), str(args.x86_64_worker), "-output", str(out_path)],
            check=True,
        )
        make_executable(out_path)
        print(f"[ok] staged arch slices + universal sidecar -> {BINARIES_DIR}")
        return 0

    if not args.target or not args.worker:
        print("[err] stage-sidecar requires --target and --worker (or --universal)", file=sys.stderr)
        return 1
    ext = ".exe" if "windows" in args.target else ""
    out_path = BINARIES_DIR / f"twinsub-render-worker-{args.target}{ext}"
    shutil.copy2(args.worker, out_path)
    make_executable(out_path)
    print(f"[ok] staged sidecar -> {out_path} ({out_path.stat().st_size} bytes)")
    return 0


def cmd_package_portable_zip(args: argparse.Namespace) -> int:
    out_zip: Path = args.out
    out_zip.parent.mkdir(parents=True, exist_ok=True)
    folder_prefix = out_zip.stem

    readme_text = (
        "TwinSub v2 Portable Edition (Windows x64)\n"
        "==========================================\n\n"
        "1. Keep all extracted files in the same directory (TwinSub-v2.exe, twinsub-render-worker.exe, and WebView2Loader.dll if present).\n"
        "2. Double-click TwinSub-v2.exe to launch (zero .NET / Python runtime required).\n"
        "3. twinsub.exe is the matching CLI tool sharing the exact same core engine.\n"
        "4. Open-source notices and full license texts are included in THIRD-PARTY-NOTICES.md and LICENSES/.\n"
    )

    webview2_loader = args.webview2_loader
    if webview2_loader is None:
        sibling = args.desktop_exe.parent / "WebView2Loader.dll"
        if sibling.is_file():
            webview2_loader = sibling

    with zipfile.ZipFile(out_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        zf.write(args.desktop_exe, f"{folder_prefix}/TwinSub-v2.exe")
        if webview2_loader is not None:
            zf.write(webview2_loader, f"{folder_prefix}/WebView2Loader.dll")
            print(f"[ok] bundled WebView2Loader.dll from {webview2_loader}")
        zf.write(args.worker_exe, f"{folder_prefix}/twinsub-render-worker.exe")
        zf.write(args.cli_exe, f"{folder_prefix}/twinsub.exe")
        zf.write(ROOT / "LICENSE", f"{folder_prefix}/LICENSE")
        zf.write(ROOT / "docs" / "THIRD-PARTY-NOTICES.md", f"{folder_prefix}/THIRD-PARTY-NOTICES.md")
        for lic in sorted((ROOT / "LICENSES").iterdir()):
            if lic.is_file():
                zf.write(lic, f"{folder_prefix}/LICENSES/{lic.name}")
        zf.writestr(f"{folder_prefix}/README-PORTABLE.txt", readme_text)

    size_mb = out_zip.stat().st_size / (1024 * 1024)
    print(f"[ok] wrote portable zip -> {out_zip} ({size_mb:.2f} MB)")
    return 0


def cmd_write_checksums(args: argparse.Namespace) -> int:
    target_dir: Path = args.dir
    files = sorted(
        p for p in target_dir.rglob("*") if p.is_file() and p.name != args.out.name
    )
    lines = [f"{sha256_file(p)}  {p.relative_to(target_dir).as_posix()}" for p in files]
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"[ok] wrote {args.out} ({len(lines)} artifact(s))")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="TwinSub v2 release packaging helper.")
    sub = parser.add_subparsers(dest="command", required=True)

    p_stage = sub.add_parser("stage-sidecar", help="Stage twinsub-render-worker sidecar for Tauri.")
    p_stage.add_argument("--target", help="Rust target triple")
    p_stage.add_argument("--worker", type=Path, help="Path to built twinsub-render-worker binary")
    p_stage.add_argument("--universal", action="store_true", help="Create macOS universal binary via lipo")
    p_stage.add_argument("--arm64-worker", type=Path)
    p_stage.add_argument("--x86_64-worker", type=Path)
    p_stage.set_defaults(func=cmd_stage_sidecar)

    p_zip = sub.add_parser("package-portable-zip", help="Package Windows portable ZIP archive.")
    p_zip.add_argument("--desktop-exe", type=Path, required=True)
    p_zip.add_argument("--worker-exe", type=Path, required=True)
    p_zip.add_argument("--cli-exe", type=Path, required=True)
    p_zip.add_argument("--webview2-loader", type=Path, default=None)
    p_zip.add_argument("--out", type=Path, required=True)
    p_zip.set_defaults(func=cmd_package_portable_zip)

    p_sum = sub.add_parser("write-checksums", help="Emit SHA256SUMS.txt for release artifacts.")
    p_sum.add_argument("--dir", type=Path, required=True)
    p_sum.add_argument("--out", type=Path, required=True)
    p_sum.set_defaults(func=cmd_write_checksums)

    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
