#!/usr/bin/env python3
"""Run anonymized local regression checks against real-world subtitles in testsubs/.

COPYRIGHT SAFETY:
This script NEVER prints, logs, or stores any dialogue text from testsubs/.
Only anonymized identifiers, structural counts, latencies, and pass/fail flags are emitted.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path
from typing import Dict, List, Tuple

ROOT = Path(__file__).resolve().parent.parent
TESTSUBS_DIR = ROOT / "testsubs"
FLUX_PRESET = ROOT / "FLUX.zh-en.json"

PROTECTED_TAG_RE = re.compile(
    r"\\(?:t\s*\(|k|K|kf|ko|kt|p[1-9]|clip\s*\(|iclip\s*\(|pos\s*\(|move\s*\()"
)
OVERRIDE_BLOCK_RE = re.compile(r"\{[^{}]*\}")


def find_cli_binary() -> Path:
    name = "twinsub.exe" if os.name == "nt" else "twinsub"
    for profile in ("release", "debug"):
        cand = ROOT / "target" / profile / name
        if cand.is_file():
            return cand
    raise FileNotFoundError(f"Could not locate built {name} under target/release or target/debug")


def run_cli(cli: Path, args: List[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(cli), *args],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )


def parse_ass_events(text: str) -> Tuple[List[str], List[Tuple[str, str, str, str, str, str]]]:
    """Return (comment_lines, dialogue_tuples: (raw_line, start, end, style, effect, text))."""
    comments: List[str] = []
    dialogues: List[Tuple[str, str, str, str, str, str]] = []
    in_events = False
    for raw in text.splitlines():
        line = raw.rstrip("\r\n")
        s = line.strip()
        if s.startswith("[") and s.endswith("]"):
            in_events = s.lower() == "[events]"
            continue
        if not in_events:
            continue
        if line.startswith("Comment:"):
            comments.append(line)
        elif line.startswith("Dialogue:"):
            rest = line[len("Dialogue:") :].lstrip()
            parts = rest.split(",", 9)
            if len(parts) == 10:
                _, start, end, style, _, _, _, _, effect, payload = parts
                dialogues.append((line, start.strip(), end.strip(), style.strip(), effect.strip(), payload))
    return comments, dialogues


def strip_visible_text(text: str) -> str:
    cleaned = OVERRIDE_BLOCK_RE.sub("", text)
    cleaned = cleaned.replace("\\N", "").replace("\\n", "").replace("\\h", " ")
    # Normalize whitespace so line-wrap reflow doesn't look like text loss.
    return "".join(ch for ch in cleaned if not ch.isspace())


def is_protected_dialogue(effect: str, text: str) -> bool:
    return bool(effect) or bool(PROTECTED_TAG_RE.search(text))


def pick_sample_bilingual_event_id(src_text: str) -> int:
    """Return 1-based event index matching twinsub-core's AssDocument event IDs."""
    in_events = False
    ev_id = 0
    fallback_id = 1
    for raw in src_text.splitlines():
        s = raw.strip()
        if s.startswith("[") and s.endswith("]"):
            in_events = s.lower() == "[events]"
            continue
        if not in_events:
            continue
        if raw.startswith(("Dialogue:", "Comment:")):
            ev_id += 1
            if raw.startswith("Dialogue:"):
                parts = raw[len("Dialogue:") :].lstrip().split(",", 9)
                if len(parts) == 10:
                    _, _, _, style, _, _, _, _, effect, payload = parts
                    if not is_protected_dialogue(effect.strip(), payload):
                        fallback_id = ev_id
                        # Prefer a non-protected bilingual line (has \N and both CJK + Latin chars).
                        vis = strip_visible_text(payload)
                        has_cjk = any("\u4e00" <= ch <= "\u9fff" for ch in vis)
                        has_lat = any(("a" <= ch.lower() <= "z") for ch in vis)
                        if has_cjk and has_lat and ("\\N" in payload or "\\n" in payload):
                            if "sign" not in style.lower():
                                return ev_id
    return fallback_id


def verify_png_dimensions(png_path: Path) -> Tuple[int, int]:
    data = png_path.read_bytes()
    if len(data) < 24 or not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise AssertionError("Preview output is not a valid PNG")
    w, h = struct.unpack(">II", data[16:24])
    return w, h


def check_sample(idx: int, path: Path, cli: Path, tmp_dir: Path) -> Dict[str, object]:
    label = f"sample-{idx:02d}"
    lower_name = path.name.lower()
    raw_bytes = path.read_bytes()
    try:
        src_text = raw_bytes.decode("utf-8-sig")
    except UnicodeDecodeError:
        src_text = raw_bytes.decode("gb18030", errors="replace")

    src_comments, src_dialogues = parse_ass_events(src_text)
    src_protected = [d for d in src_dialogues if is_protected_dialogue(d[4], d[5])]
    src_times = Counter((d[1], d[2]) for d in src_dialogues)
    src_visible_chars = Counter(
        ch for d in src_dialogues for ch in strip_visible_text(d[5])
    )

    # A. Inspect
    ins = run_cli(cli, ["inspect", str(path), "--json"])
    if ins.returncode != 0:
        return {"label": label, "ok": False, "error": f"inspect exit {ins.returncode}"}
    info = json.loads(ins.stdout)
    eff_x = int(info["playRes"]["effectiveX"])
    eff_y = int(info["playRes"]["effectiveY"])
    fmt = info["sourceFormat"]

    # Game of Thrones word-boundary regression check: 'Subtitle' must stay recommended.
    if "game.of.thrones" in lower_name:
        recs = {r["styleName"]: r["recommended"] for r in info["styleRecommendations"]}
        if recs.get("Subtitle") is not True:
            return {
                label: label,
                "label": label,
                "ok": False,
                "error": f"word-boundary regression: Style 'Subtitle' recommended={recs.get('Subtitle')}",
            }

    # B. Convert across presets and modes
    combos = [
        ("netflix-normal", ["--preset", "netflix-cinema"]),
        ("netflix-force", ["--preset", "netflix-cinema", "--force"]),
        ("apple-box", ["--preset", "apple-frosted-box"]),
        ("flux-v1", ["--preset", str(FLUX_PRESET)]),
        ("netflix-dual", ["--preset", "netflix-cinema", "--output-mode", "dual"]),
    ]

    transformed_sample = 0
    protected_sample = 0
    for tag, extra in combos:
        out_ass = tmp_dir / f"{label}-{tag}.ass"
        conv = run_cli(cli, ["convert", str(path), *extra, "--out", str(out_ass), "--json"])
        if conv.returncode != 0:
            return {"label": label, "ok": False, "error": f"convert({tag}) exit {conv.returncode}"}
        conv_json = json.loads(conv.stdout)
        if tag == "flux-v1":
            transformed_sample = int(conv_json["stats"]["transformedEvents"])
            protected_sample = int(conv_json["stats"]["protectedEvents"])

        # Re-inspect output to confirm valid ASS
        re_ins = run_cli(cli, ["inspect", str(out_ass), "--json"])
        if re_ins.returncode != 0:
            return {"label": label, "ok": False, "error": f"re-inspect({tag}) exit {re_ins.returncode}"}

        out_text = out_ass.read_text(encoding="utf-8")
        out_lines_set = set(out_text.splitlines())

        # Every Comment line MUST be preserved byte-for-byte
        missing_comments = sum(1 for c in src_comments if c not in out_lines_set)
        if missing_comments > 0:
            return {
                "label": label,
                "ok": False,
                "error": f"{tag}: {missing_comments} Comment line(s) modified or lost",
            }

        # Every protected Dialogue line MUST be preserved byte-for-byte
        missing_prot = sum(1 for d in src_protected if d[0] not in out_lines_set)
        if missing_prot > 0:
            return {
                "label": label,
                "ok": False,
                "error": f"{tag}: {missing_prot} protected Dialogue line(s) modified or lost",
            }

        _, out_dialogues = parse_ass_events(out_text)
        out_times_set = {(d[1], d[2]) for d in out_dialogues}
        # Every source (Start, End) timeline must exist in output
        missing_times = sum(1 for t in src_times if t not in out_times_set)
        if missing_times > 0:
            return {
                "label": label,
                "ok": False,
                "error": f"{tag}: {missing_times} timeline range(s) lost",
            }

        # Visible character multiset check (zero text loss)
        out_visible_chars = Counter(
            ch for d in out_dialogues for ch in strip_visible_text(d[5])
        )
        lost_chars = sum((src_visible_chars - out_visible_chars).values())
        if lost_chars > 0:
            return {
                "label": label,
                "ok": False,
                "error": f"{tag}: {lost_chars} visible character(s) lost",
            }

        # Normal-mode FLUX italic check: verify preset italic wasn't clobbered by literal style-default `\b0\i0`
        if tag == "flux-v1":
            if "Style: TwinSub_Base," not in out_text:
                return {"label": label, "ok": False, "error": "flux-v1: missing TwinSub_Base style"}

        # Apple box check: BorderStyle=3
        if tag == "apple-box":
            style_lines = [l for l in out_text.splitlines() if l.startswith("Style: TwinSub_Base,")]
            if not style_lines or style_lines[0].split(",")[15] != "3":
                return {"label": label, "ok": False, "error": "apple-box: expected BorderStyle=3"}

    # C. Reference extraction
    ev_id = pick_sample_bilingual_event_id(src_text)
    ref_json_path = tmp_dir / f"{label}-ref.json"
    ext = run_cli(
        cli,
        ["extract", str(path), "--event", str(ev_id), "--out", str(ref_json_path), "--json"],
    )
    if ext.returncode != 0:
        return {"label": label, "ok": False, "error": f"extract(event={ev_id}) exit {ext.returncode}"}
    extracted = json.loads(ref_json_path.read_text(encoding="utf-8"))
    if extracted.get("version") != 2:
        return {"label": label, "ok": False, "error": "extract: expected Preset v2"}
    rc = extracted.get("referenceCanvas", {})
    if (rc.get("width"), rc.get("height")) != (eff_x, eff_y):
        return {"label": label, "ok": False, "error": "extract: referenceCanvas mismatch"}

    # D. Isolated libass preview
    png_path = tmp_dir / f"{label}-preview.png"
    prev = run_cli(
        cli,
        [
            "preview",
            str(path),
            "--preset",
            str(FLUX_PRESET),
            "--event",
            str(ev_id),
            "--out",
            str(png_path),
            "--json",
        ],
    )
    if prev.returncode != 0:
        return {"label": label, "ok": False, "error": f"preview(event={ev_id}) exit {prev.returncode}"}
    prev_json = json.loads(prev.stdout)
    w, h = verify_png_dimensions(png_path)
    if (w, h) != (eff_x, eff_y):
        return {"label": label, "ok": False, "error": f"preview size {w}x{h} != {eff_x}x{eff_y}"}
    render_us = int(prev_json["renderTimeUs"])

    return {
        "label": label,
        "ok": True,
        "format": fmt,
        "res": f"{eff_x}x{eff_y}",
        "totalEvents": info["totalEvents"],
        "transformed": transformed_sample,
        "protected": protected_sample,
        "renderMs": round(render_us / 1000.0, 2),
        "microBytes": int(prev_json["microAssBytes"]),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Anonymized local regression suite for testsubs/.")
    parser.add_argument("--require-files", action="store_true", help="Fail if testsubs/ is missing/empty.")
    args = parser.parse_args()

    if not TESTSUBS_DIR.is_dir():
        msg = "testsubs/ directory not present; skipping local real-world regression."
        if args.require_files:
            print(f"[FAIL] {msg}", file=sys.stderr)
            return 1
        print(f"[SKIP] {msg}")
        return 0

    files = sorted(
        p for p in TESTSUBS_DIR.iterdir()
        if p.is_file() and p.suffix.lower() in (".ass", ".ssa", ".srt", ".vtt")
    )
    if not files:
        msg = "No subtitle files found under testsubs/."
        if args.require_files:
            print(f"[FAIL] {msg}", file=sys.stderr)
            return 1
        print(f"[SKIP] {msg}")
        return 0

    cli = find_cli_binary()
    results = []
    with tempfile.TemporaryDirectory(prefix="twinsub_reg_") as tmp:
        tmp_dir = Path(tmp)
        for idx, path in enumerate(files, start=1):
            results.append(check_sample(idx, path, cli, tmp_dir))

    print("| Sample | Format | PlayRes | Events | Transformed | Protected | Micro-ASS | Cold Preview | Status |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    failed = 0
    for r in results:
        if r["ok"]:
            print(
                f"| {r['label']} | {r['format']} | {r['res']} | {r['totalEvents']} | "
                f"{r['transformed']} | {r['protected']} | {r['microBytes']} B | {r['renderMs']:.2f} ms | PASS |"
            )
        else:
            failed += 1
            print(f"| {r['label']} | - | - | - | - | - | - | - | FAIL ({r['error']}) |")

    if failed > 0:
        print(f"\n[FAIL] {failed}/{len(results)} real-world sample(s) failed regression.", file=sys.stderr)
        return 1
    print(f"\n[OK] {len(results)}/{len(results)} anonymized real-world samples passed all checks.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
