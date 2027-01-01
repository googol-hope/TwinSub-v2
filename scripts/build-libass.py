#!/usr/bin/env python3
"""Reproducible static builder for libass and its dependencies with SHA-256 verification.

Builds into `vendor/libass/<target>/` and emits `manifest.sha256`.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path
from typing import Dict, List, Optional

ROOT = Path(__file__).resolve().parent.parent

PACKAGES = [
    {
        "name": "zlib",
        "version": "1.4",
        "url": "https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.xz",
        "fallback_url": None,
        "filename": "zlib-1.4.tar.xz",
        "sha256": "4f11c512053d7bab8d9e9b89bde3575add3e4c50a383b42ef6cb837035fc5a7c",
        "build_system": "cmake",
    },
    {
        "name": "libpng",
        "version": "1.6.59",
        "url": "https://github.com/pnggroup/libpng/archive/v1.6.59.tar.gz",
        "fallback_url": None,
        "filename": "libpng-1.6.59.tar.gz",
        "sha256": "2540302a1844ad2b2b501977abecfa850f265f97b78f065a712ab4074a89f5b5",
        "build_system": "cmake",
    },
    {
        "name": "fribidi",
        "version": "1.0.18",
        "url": "https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz",
        "fallback_url": None,
        "filename": "fribidi-1.0.18.tar.xz",
        "sha256": "1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f",
        "build_system": "meson",
    },
    {
        "name": "freetype",
        "version": "2.15.0",
        "url": "https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz",
        "fallback_url": "https://downloads.sourceforge.net/project/freetype/freetype2/2.15.0/freetype-2.15.0.tar.xz",
        "filename": "freetype-2.15.0.tar.xz",
        "sha256": "93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5",
        "build_system": "meson",
    },
    {
        "name": "harfbuzz",
        "version": "15.2.0",
        "url": "https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz",
        "fallback_url": None,
        "filename": "harfbuzz-15.2.0.tar.xz",
        "sha256": "e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb",
        "build_system": "meson",
    },
    {
        "name": "libass",
        "version": "0.17.5",
        "url": "https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz",
        "fallback_url": None,
        "filename": "libass-0.17.5.tar.xz",
        "sha256": "2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc",
        "build_system": "meson",
    },
]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def run(cmd: List[str], env: Optional[Dict[str, str]] = None, cwd: Optional[Path] = None) -> None:
    print(f"+ {' '.join(cmd)}", flush=True)
    subprocess.run(cmd, env=env, cwd=cwd, check=True)


def find_meson() -> str:
    venv_scripts = ROOT / ".venv-build" / ("Scripts" if os.name == "nt" else "bin")
    for candidate in (venv_scripts / "meson.exe", venv_scripts / "meson"):
        if candidate.exists():
            return str(candidate)
    found = shutil.which("meson")
    if found:
        return found
    raise RuntimeError("meson not found. Install it in .venv-build or on PATH.")


def find_pkg_config() -> str:
    for name in ("pkgconf", "pkg-config"):
        found = shutil.which(name)
        if found:
            return found
    raise RuntimeError("Neither pkgconf nor pkg-config found on PATH.")


def detect_default_target() -> str:
    sys_name = platform.system().lower()
    mach = platform.machine().lower()
    if sys_name == "windows":
        if "arm" in mach:
            return "aarch64-pc-windows-msvc"
        if shutil.which("cl") and not shutil.which("gcc"):
            return "x86_64-pc-windows-msvc"
        return "x86_64-pc-windows-gnu"
    if sys_name == "darwin":
        if "arm" in mach or "aarch64" in mach:
            return "aarch64-apple-darwin"
        return "x86_64-apple-darwin"
    if "aarch64" in mach or "arm64" in mach:
        return "aarch64-unknown-linux-gnu"
    return "x86_64-unknown-linux-gnu"


def download_and_verify(pkg: dict, dl_dir: Path) -> Path:
    dl_dir.mkdir(parents=True, exist_ok=True)
    dest = dl_dir / pkg["filename"]
    if dest.exists():
        actual = sha256_file(dest)
        if actual == pkg["sha256"]:
            print(f"[ok] cached {pkg['filename']} ({actual[:12]}...)")
            return dest
        print(f"[warn] cached {pkg['filename']} hash mismatch ({actual}), re-downloading")
        dest.unlink()

    urls = [pkg["url"]]
    if pkg.get("fallback_url"):
        urls.append(pkg["fallback_url"])

    last_err: Optional[Exception] = None
    for url in urls:
        try:
            print(f"[dl] {url}", flush=True)
            req = urllib.request.Request(url, headers={"User-Agent": "TwinSub-build-libass/1.0"})
            with urllib.request.urlopen(req, timeout=120) as resp, dest.open("wb") as out:
                shutil.copyfileobj(resp, out)
            actual = sha256_file(dest)
            if actual != pkg["sha256"]:
                dest.unlink(missing_ok=True)
                raise RuntimeError(
                    f"SHA-256 mismatch for {pkg['filename']}: expected {pkg['sha256']}, got {actual}"
                )
            print(f"[ok] verified {pkg['filename']} ({actual[:12]}...)")
            return dest
        except Exception as e:
            last_err = e
            print(f"[warn] failed downloading from {url}: {e}", file=sys.stderr)
    raise RuntimeError(f"Failed to download {pkg['filename']}: {last_err}")


def extract_archive(archive: Path, src_root: Path, pkg_name: str) -> Path:
    target_dir = src_root / pkg_name
    if target_dir.exists():
        shutil.rmtree(target_dir)
    tmp_dir = src_root / f".extract-{pkg_name}"
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)

    with tarfile.open(archive, "r:*") as tf:
        try:
            tf.extractall(tmp_dir, filter="data")
        except TypeError:
            tf.extractall(tmp_dir)

    children = [p for p in tmp_dir.iterdir() if p.is_dir()]
    if len(children) != 1:
        raise RuntimeError(f"Expected single top-level dir in {archive}, found {children}")
    shutil.move(str(children[0]), str(target_dir))
    shutil.rmtree(tmp_dir, ignore_errors=True)
    return target_dir


def to_posix(p: Path) -> str:
    return p.resolve().as_posix()


def ensure_zlib_artifacts(prefix: Path, is_msvc: bool) -> None:
    lib_dir = prefix / "lib"
    pc_dir = lib_dir / "pkgconfig"
    pc_dir.mkdir(parents=True, exist_ok=True)
    if not is_msvc:
        # CMake zlib on MinGW may emit libzlibstatic.a or libzs.a or libz.a
        libz = lib_dir / "libz.a"
        if not libz.exists():
            for cand in ("libzlibstatic.a", "libzs.a", "libzlib.a"):
                src = lib_dir / cand
                if src.exists():
                    shutil.copy2(src, libz)
                    break
        pc_file = pc_dir / "zlib.pc"
        pc_text = (
            f"prefix={to_posix(prefix)}\n"
            f"exec_prefix=${{prefix}}\n"
            f"libdir=${{exec_prefix}}/lib\n"
            f"includedir=${{prefix}}/include\n\n"
            f"Name: zlib\n"
            f"Description: zlib compression library\n"
            f"Version: 1.4\n"
            f"Libs: -L${{libdir}} -lz\n"
            f"Cflags: -I${{includedir}}\n"
        )
        pc_file.write_text(pc_text, encoding="utf-8")
    else:
        libz = lib_dir / "zlibstatic.lib"
        if not libz.exists():
            for cand in ("libzs.lib", "zs.lib", "z.lib", "zlib.lib"):
                src = lib_dir / cand
                if src.exists():
                    shutil.copy2(src, libz)
                    break
        pc_file = pc_dir / "zlib.pc"
        pc_text = (
            f"prefix={to_posix(prefix)}\n"
            f"exec_prefix=${{prefix}}\n"
            f"libdir=${{exec_prefix}}/lib\n"
            f"includedir=${{prefix}}/include\n\n"
            f"Name: zlib\n"
            f"Description: zlib compression library\n"
            f"Version: 1.4\n"
            f"Libs: -L${{libdir}} -lzlibstatic\n"
            f"Cflags: -I${{includedir}}\n"
        )
        pc_file.write_text(pc_text, encoding="utf-8")


def ensure_libpng_artifacts(prefix: Path, is_msvc: bool) -> None:
    lib_dir = prefix / "lib"
    pc_dir = lib_dir / "pkgconfig"
    pc_dir.mkdir(parents=True, exist_ok=True)
    if not is_msvc:
        libpng16 = lib_dir / "libpng16.a"
        if not libpng16.exists():
            for cand in ("libpng16_static.a", "libpng.a", "liblibpng16.a"):
                src = lib_dir / cand
                if src.exists():
                    shutil.copy2(src, libpng16)
                    break
        libpng = lib_dir / "libpng.a"
        if libpng16.exists() and not libpng.exists():
            shutil.copy2(libpng16, libpng)
        for name in ("libpng16.pc", "libpng.pc"):
            pc_text = (
                f"prefix={to_posix(prefix)}\n"
                f"exec_prefix=${{prefix}}\n"
                f"libdir=${{exec_prefix}}/lib\n"
                f"includedir=${{prefix}}/include/libpng16\n\n"
                f"Name: libpng\n"
                f"Description: Loads and saves PNG files\n"
                f"Version: 1.6.59\n"
                f"Requires.private: zlib\n"
                f"Libs: -L${{libdir}} -lpng16\n"
                f"Libs.private: -lm -lz\n"
                f"Cflags: -I${{includedir}}\n"
            )
            (pc_dir / name).write_text(pc_text, encoding="utf-8")
    else:
        libpng16 = lib_dir / "libpng16_static.lib"
        if not libpng16.exists():
            for cand in ("libpng16.lib", "png16_static.lib", "png16.lib"):
                src = lib_dir / cand
                if src.exists():
                    shutil.copy2(src, libpng16)
                    break
        for name in ("libpng16.pc", "libpng.pc"):
            pc_text = (
                f"prefix={to_posix(prefix)}\n"
                f"exec_prefix=${{prefix}}\n"
                f"libdir=${{exec_prefix}}/lib\n"
                f"includedir=${{prefix}}/include/libpng16\n\n"
                f"Name: libpng\n"
                f"Description: Loads and saves PNG files\n"
                f"Version: 1.6.59\n"
                f"Requires.private: zlib\n"
                f"Libs: -L${{libdir}} -llibpng16_static\n"
                f"Libs.private: -lzlibstatic\n"
                f"Cflags: -I${{includedir}}\n"
            )
            (pc_dir / name).write_text(pc_text, encoding="utf-8")


def write_manifest(prefix: Path) -> Path:
    entries: List[str] = []
    lib_dir = prefix / "lib"
    for p in sorted(lib_dir.iterdir()):
        if p.is_file() and p.suffix.lower() in (".a", ".lib"):
            rel = p.relative_to(prefix).as_posix()
            entries.append(f"{sha256_file(p)}  {rel}")
    ass_h = prefix / "include" / "ass" / "ass.h"
    if not ass_h.exists():
        raise RuntimeError(f"Expected header missing: {ass_h}")
    entries.append(f"{sha256_file(ass_h)}  include/ass/ass.h")
    manifest = prefix / "manifest.sha256"
    manifest.write_text("\n".join(entries) + "\n", encoding="utf-8")
    print(f"[ok] wrote {manifest} ({len(entries)} artifacts)")
    return manifest


def check_manifest(prefix: Path) -> bool:
    manifest = prefix / "manifest.sha256"
    if not manifest.exists():
        print(f"[err] missing manifest: {manifest}", file=sys.stderr)
        return False
    lines = [l.strip() for l in manifest.read_text(encoding="utf-8").splitlines() if l.strip()]
    if not lines:
        print(f"[err] empty manifest: {manifest}", file=sys.stderr)
        return False
    for line in lines:
        parts = line.split(None, 1)
        if len(parts) != 2:
            print(f"[err] malformed manifest line: {line}", file=sys.stderr)
            return False
        expected, rel = parts
        target = prefix / rel
        if not target.exists():
            print(f"[err] missing file: {target}", file=sys.stderr)
            return False
        actual = sha256_file(target)
        if actual != expected:
            print(f"[err] hash mismatch for {rel}: expected {expected}, got {actual}", file=sys.stderr)
            return False
    print(f"[ok] verified {len(lines)} artifacts in {prefix}")
    return True


def build_all(target: str, force: bool) -> None:
    prefix = ROOT / "vendor" / "libass" / target
    if not force and (prefix / "manifest.sha256").exists() and check_manifest(prefix):
        print(f"[ok] valid prebuilt vendor prefix found at {prefix}")
        return

    is_windows = "windows" in target
    is_msvc = "msvc" in target
    is_macos = "apple-darwin" in target
    is_linux = "linux" in target

    host_mach = platform.machine().lower()
    want_x86_64 = target.startswith("x86_64")
    want_arm64 = target.startswith("aarch64")
    osx_arch = "x86_64" if want_x86_64 else "arm64"
    is_macos_cross = is_macos and (
        (want_x86_64 and host_mach in ("arm64", "aarch64"))
        or (want_arm64 and host_mach in ("x86_64", "amd64"))
    )

    meson = find_meson()
    pkg_config = find_pkg_config()
    cmake = shutil.which("cmake")
    ninja = shutil.which("ninja")
    if not cmake or not ninja:
        raise RuntimeError("cmake and ninja are required on PATH.")

    build_root = ROOT / ".venv-build" / "work" / target
    dl_dir = ROOT / ".venv-build" / "downloads"
    src_root = build_root / "src"
    bld_root = build_root / "build"

    if prefix.exists():
        shutil.rmtree(prefix)
    prefix.mkdir(parents=True, exist_ok=True)
    src_root.mkdir(parents=True, exist_ok=True)
    bld_root.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    pc_dir = str((prefix / "lib" / "pkgconfig").resolve())
    if is_linux:
        # Keep system pkg-config directories accessible so fontconfig.pc resolves.
        existing = env.get("PKG_CONFIG_PATH", "")
        env["PKG_CONFIG_PATH"] = f"{pc_dir}{os.pathsep}{existing}" if existing else pc_dir
        env.pop("PKG_CONFIG_LIBDIR", None)
    else:
        env["PKG_CONFIG_PATH"] = pc_dir
        env["PKG_CONFIG_LIBDIR"] = pc_dir
    env["PKG_CONFIG"] = pkg_config
    # Avoid leaking system flags or forcing dynamic linking.
    if is_msvc:
        env["CC"] = "cl"
        env["CXX"] = "cl"
    elif is_windows:
        env.setdefault("CFLAGS", "-O2")
        env.setdefault("CXXFLAGS", "-O2")
    elif is_macos:
        env["MACOSX_DEPLOYMENT_TARGET"] = "11.0"

    meson_extra: List[str] = []
    if is_macos_cross:
        cpu_family = "x86_64" if want_x86_64 else "aarch64"
        cross_file = bld_root / f"cross-{target}.ini"
        cross_text = (
            "[binaries]\n"
            "c = 'clang'\n"
            "cpp = 'clang++'\n"
            "ar = 'ar'\n"
            "strip = 'strip'\n"
            f"pkgconfig = '{pkg_config}'\n\n"
            "[built-in options]\n"
            f"c_args = ['-arch', '{osx_arch}', '-mmacosx-version-min=11.0']\n"
            f"cpp_args = ['-arch', '{osx_arch}', '-mmacosx-version-min=11.0']\n"
            f"c_link_args = ['-arch', '{osx_arch}', '-mmacosx-version-min=11.0']\n"
            f"cpp_link_args = ['-arch', '{osx_arch}', '-mmacosx-version-min=11.0']\n\n"
            "[host_machine]\n"
            "system = 'darwin'\n"
            f"cpu_family = '{cpu_family}'\n"
            f"cpu = '{osx_arch}'\n"
            "endian = 'little'\n"
        )
        cross_file.write_text(cross_text, encoding="utf-8")
        meson_extra = ["--cross-file", str(cross_file)]
        print(f"[info] macOS cross-compile enabled ({host_mach} -> {osx_arch}) via {cross_file}")

    cmake_macos_args = (
        [
            "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0",
            f"-DCMAKE_OSX_ARCHITECTURES={osx_arch}",
        ]
        if is_macos
        else []
    )

    prefix_posix = to_posix(prefix)
    has_nasm = shutil.which("nasm") is not None and "x86_64" in target and not is_macos_cross

    for pkg in PACKAGES:
        name = pkg["name"]
        print(f"\n=== Building {name} {pkg['version']} ({target}) ===", flush=True)
        archive = download_and_verify(pkg, dl_dir)
        src_dir = extract_archive(archive, src_root, name)
        bld_dir = bld_root / name
        if bld_dir.exists():
            shutil.rmtree(bld_dir)

        if name == "zlib":
            run(
                [
                    cmake,
                    "-S",
                    str(src_dir),
                    "-B",
                    str(bld_dir),
                    "-G",
                    "Ninja",
                    "-DCMAKE_BUILD_TYPE=Release",
                    f"-DCMAKE_INSTALL_PREFIX={prefix_posix}",
                    "-DBUILD_SHARED_LIBS=OFF",
                    "-DZLIB_BUILD_TESTING=OFF",
                    "-DZLIB_BUILD_EXAMPLES=OFF",
                    "-DZLIB_BUILD_SHARED=OFF",
                    "-DZLIB_BUILD_STATIC=ON",
                    "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                    *cmake_macos_args,
                ],
                env=env,
            )
            run([cmake, "--build", str(bld_dir), "--parallel"], env=env)
            run([cmake, "--install", str(bld_dir)], env=env)
            ensure_zlib_artifacts(prefix, is_msvc)

        elif name == "libpng":
            z_lib_name = "zlibstatic.lib" if is_msvc else "libz.a"
            z_lib_path = to_posix(prefix / "lib" / z_lib_name)
            run(
                [
                    cmake,
                    "-S",
                    str(src_dir),
                    "-B",
                    str(bld_dir),
                    "-G",
                    "Ninja",
                    "-DCMAKE_BUILD_TYPE=Release",
                    f"-DCMAKE_INSTALL_PREFIX={prefix_posix}",
                    "-DBUILD_SHARED_LIBS=OFF",
                    "-DPNG_SHARED=OFF",
                    "-DPNG_STATIC=ON",
                    "-DPNG_TESTS=OFF",
                    "-DPNG_TOOLS=OFF",
                    "-DPNG_HARDWARE_OPTIMIZATIONS=OFF",
                    f"-DZLIB_ROOT={prefix_posix}",
                    f"-DZLIB_INCLUDE_DIR={prefix_posix}/include",
                    f"-DZLIB_LIBRARY={z_lib_path}",
                    "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                    *cmake_macos_args,
                ],
                env=env,
            )
            run([cmake, "--build", str(bld_dir), "--parallel"], env=env)
            run([cmake, "--install", str(bld_dir)], env=env)
            ensure_libpng_artifacts(prefix, is_msvc)

        elif name == "fribidi":
            run(
                [
                    meson,
                    "setup",
                    str(bld_dir),
                    str(src_dir),
                    f"--prefix={prefix_posix}",
                    "--libdir=lib",
                    "--buildtype=release",
                    "--default-library=static",
                    "-Ddocs=false",
                    "-Dbin=false",
                    "-Dtests=false",
                    *meson_extra,
                ],
                env=env,
            )
            run([meson, "compile", "-C", str(bld_dir)], env=env)
            run([meson, "install", "-C", str(bld_dir)], env=env)

        elif name == "freetype":
            run(
                [
                    meson,
                    "setup",
                    str(bld_dir),
                    str(src_dir),
                    f"--prefix={prefix_posix}",
                    "--libdir=lib",
                    "--buildtype=release",
                    "--default-library=static",
                    "-Dzlib=enabled",
                    "-Dpng=enabled",
                    "-Dbzip2=disabled",
                    "-Dbrotli=disabled",
                    "-Dharfbuzz=disabled",
                    "-Dhvf=disabled",
                    "-Dtests=disabled",
                    *meson_extra,
                ],
                env=env,
            )
            run([meson, "compile", "-C", str(bld_dir)], env=env)
            run([meson, "install", "-C", str(bld_dir)], env=env)

        elif name == "harfbuzz":
            run(
                [
                    meson,
                    "setup",
                    str(bld_dir),
                    str(src_dir),
                    f"--prefix={prefix_posix}",
                    "--libdir=lib",
                    "--buildtype=release",
                    "--default-library=static",
                    "-Dfreetype=enabled",
                    "-Dglib=disabled",
                    "-Dgobject=disabled",
                    "-Dcairo=disabled",
                    "-Dicu=disabled",
                    "-Dgraphite2=disabled",
                    "-Dtests=disabled",
                    "-Ddocs=disabled",
                    "-Dutilities=disabled",
                    "-Dbenchmark=disabled",
                    *meson_extra,
                ],
                env=env,
            )
            run([meson, "compile", "-C", str(bld_dir)], env=env)
            run([meson, "install", "-C", str(bld_dir)], env=env)

        elif name == "libass":
            args = [
                meson,
                "setup",
                str(bld_dir),
                str(src_dir),
                f"--prefix={prefix_posix}",
                "--libdir=lib",
                "--buildtype=release",
                "--default-library=static",
                "-Dtest=disabled",
                "-Dcompare=disabled",
                "-Dprofile=disabled",
                "-Dfuzz=disabled",
                "-Dlibunibreak=disabled",
                f"-Dasm={'enabled' if has_nasm else 'disabled'}",
                *meson_extra,
            ]
            if is_windows:
                args += ["-Ddirectwrite=enabled", "-Dfontconfig=disabled", "-Dcoretext=disabled"]
            elif is_macos:
                args += ["-Dcoretext=enabled", "-Dfontconfig=disabled", "-Ddirectwrite=disabled"]
            elif is_linux:
                args += ["-Dfontconfig=enabled", "-Ddirectwrite=disabled", "-Dcoretext=disabled"]
            run(args, env=env)
            run([meson, "compile", "-C", str(bld_dir)], env=env)
            run([meson, "install", "-C", str(bld_dir)], env=env)

    if is_msvc:
        # Meson outputs `lib<name>.a` even on MSVC; normalize to `<name>.lib` so link.exe resolves `static=<name>`.
        lib_dir = prefix / "lib"
        for p in list(lib_dir.glob("lib*.a")):
            stem = p.stem
            if stem.startswith("lib"):
                out_lib = lib_dir / f"{stem[3:]}.lib"
                if not out_lib.exists():
                    shutil.copy2(p, out_lib)

    write_manifest(prefix)


def main() -> int:
    parser = argparse.ArgumentParser(description="Build static libass + deps with SHA-256 checks.")
    parser.add_argument("--target", default=detect_default_target(), help="Rust target triple")
    parser.add_argument("--check-only", action="store_true", help="Only verify existing manifest.sha256")
    parser.add_argument("--force", action="store_true", help="Rebuild even if manifest passes")
    args = parser.parse_args()

    if args.check_only:
        prefix = ROOT / "vendor" / "libass" / args.target
        return 0 if check_manifest(prefix) else 1

    build_all(args.target, args.force)
    return 0


if __name__ == "__main__":
    sys.exit(main())
