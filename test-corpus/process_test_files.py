#!/usr/bin/env python3
"""Generates the test files with ffmpeg, checks them with symphonia-check, and renders FORMATS.md.

    process_test_files.py generate [--only REGEX] [--force]
    process_test_files.py check    [--only REGEX] [--jobs N]   (rewrites FORMATS.md and report.json)
    process_test_files.py verify   [--jobs N]                  (fails when FORMATS.md is out of date)
    process_test_files.py bench                                (prints the decode speed from report.json)
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from checks import FILES, ROOT, TOOLS_BIN, FileResult, check_all, no_core_dumps, tool_env
from corpus import Case, build_groups, lavfi_source
from model import (POST_APPEND_JUNK, POST_CONCAT, POST_EMPTY, POST_HEADER, POST_PREPEND_JUNK, POST_TRUNCATE,
                   VIDEO_SOURCE, Post)
from render import render

FORMATS_MD = ROOT / "FORMATS.md"
REPORT_JSON = ROOT / "report.json"
MAX_DIFF_LINES = 120


def ffmpeg_command(case: Case, out: Path) -> list[str]:
    inputs = ["-f", "lavfi", "-i", lavfi_source(case.source, case.channels, case.rate, case.duration)]
    maps = ["-map", "0:a"]
    if case.second:
        kind, ch, rate = case.second
        inputs += ["-f", "lavfi", "-i", lavfi_source(kind, ch, rate, case.duration)]
        maps += ["-map", "1:a"]
    if case.video:
        inputs += ["-f", "lavfi", "-i", f"{VIDEO_SOURCE}:d={case.duration}"]
        maps += ["-map", f"{len(maps) // 2}:v"]
    return [str(TOOLS_BIN / "ffmpeg"), "-hide_banner", "-loglevel", "error", "-y", *inputs, *maps,
            "-fflags", "+bitexact", "-flags:a", "+bitexact", *case.args, str(out)]


def junk(length: int) -> bytes:
    """Deterministic bytes that do not look like any format."""
    return bytes((i * 167 + 13) & 0xFF for i in range(length))


def apply_post(post: Post, sources: list[Path]) -> bytes:
    data = [p.read_bytes() for p in sources]
    amount = int(post.amount)
    if post.kind == POST_TRUNCATE:
        return data[0][: int(len(data[0]) * post.amount)]
    if post.kind == POST_HEADER:
        return data[0][:amount]
    if post.kind == POST_PREPEND_JUNK:
        return junk(amount) + data[0]
    if post.kind == POST_APPEND_JUNK:
        return data[0] + junk(amount)
    if post.kind == POST_CONCAT:
        return b"".join(data)
    if post.kind == POST_EMPTY:
        return b""
    raise ValueError(post.kind)


def generate_one(case: Case, force: bool) -> tuple[Case, str]:
    out = FILES / case.group / case.name
    if out.exists() and not force:
        return case, "exists"
    out.parent.mkdir(parents=True, exist_ok=True)

    if case.post:
        sources = [FILES / name for name in case.post.names]
        missing = [s.name for s in sources if not s.exists()]
        if missing:
            return case, f"failed: missing source {missing[0]}"
        out.write_bytes(apply_post(case.post, sources))
        return case, "created"

    # Encode next to the target so a failed run never replaces a good file, and keep the extension.
    partial = out.with_name(f"partial-{out.name}")
    proc = subprocess.run(ffmpeg_command(case, partial), capture_output=True, text=True, env=tool_env(),
                          preexec_fn=no_core_dumps)
    if proc.returncode != 0 or not partial.exists() or partial.stat().st_size == 0:
        partial.unlink(missing_ok=True)
        return case, "failed: " + (proc.stderr.strip().splitlines() or ["?"])[-1]
    partial.replace(out)
    return case, "created"


def unique_cases(pattern: re.Pattern[str] | None) -> list[Case]:
    seen: set[tuple[str, str]] = set()
    cases = []
    for group in build_groups():
        for case in group.cases:
            key = (case.group, case.name)
            if key not in seen and (not pattern or pattern.search(f"{case.group}/{case.name}")):
                seen.add(key)
                cases.append(case)
    return cases


def cmd_generate(args: argparse.Namespace) -> int:
    cases = unique_cases(re.compile(args.only) if args.only else None)
    encoded = [c for c in cases if not c.post]
    derived = [c for c in cases if c.post]
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        results = list(pool.map(lambda c: generate_one(c, args.force), encoded))
    # Files made from other files need those to exist first.
    results += [generate_one(c, args.force) for c in derived]

    failed = [(c, status) for c, status in results if status.startswith("failed")]
    created = sum(status == "created" for _, status in results)
    print(f"{created} created, {len(results) - created - len(failed)} already present, {len(failed)} failed", file=sys.stderr)
    for case, status in failed:
        print(f"  {case.group}/{case.name}: {status}", file=sys.stderr)
    return 1 if failed else 0


def run_checks(args: argparse.Namespace) -> list[FileResult]:
    print(f"checking {sum(1 for p in FILES.rglob('*') if p.is_file())} files", file=sys.stderr)
    return check_all(getattr(args, "only", None), args.jobs)


def cmd_check(args: argparse.Namespace) -> int:
    results = run_checks(args)
    REPORT_JSON.write_text(json.dumps(
        [{"group": r.group, "name": r.name, "size": r.size, "probe": r.probe, "ffmpeg_decodes": r.ffmpeg_decodes,
          "outcomes": [{"reference": o.reference, "result": o.result, "report": o.report} for o in r.outcomes]}
         for r in results], indent=1))
    if args.only:
        print("partial run, FORMATS.md not updated", file=sys.stderr)
        return 0
    FORMATS_MD.write_text(render(results))
    print(f"wrote {FORMATS_MD}", file=sys.stderr)
    return 0


def cmd_verify(args: argparse.Namespace) -> int:
    expected = FORMATS_MD.read_text() if FORMATS_MD.exists() else ""
    actual = render(run_checks(args))
    if actual == expected:
        print("FORMATS.md is up to date", file=sys.stderr)
        return 0
    diff = list(difflib.unified_diff(expected.splitlines(), actual.splitlines(), "FORMATS.md", "generated", lineterm=""))
    print("\n".join(diff[:MAX_DIFF_LINES]), file=sys.stderr)
    if len(diff) > MAX_DIFF_LINES:
        print(f"... {len(diff) - MAX_DIFF_LINES} more lines", file=sys.stderr)
    print("FORMATS.md is out of date: run `just corpus-check` and commit the result", file=sys.stderr)
    return 1


def cmd_bench(_args: argparse.Namespace) -> int:
    data = json.loads(REPORT_JSON.read_text())
    rows: dict[str, list[float]] = {}
    for entry in data:
        report = entry["outcomes"][0]["report"]
        seconds, rate, frames = report.get("decode_seconds"), report.get("sample_rate"), report.get("decoded_frames")
        if seconds and rate and frames:
            rows.setdefault(entry["group"], []).append((frames / rate) / seconds)
    print(f"{'group':<14} {'files':>5} {'min x':>9} {'median x':>9}   (x = times faster than real time)")
    for group, speeds in sorted(rows.items()):
        speeds.sort()
        print(f"{group:<14} {len(speeds):>5} {speeds[0]:>9.0f} {speeds[len(speeds) // 2]:>9.0f}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    jobs = os.cpu_count() or 1

    gen = sub.add_parser("generate", help="create the missing files with ffmpeg")
    gen.add_argument("--only")
    gen.add_argument("--force", action="store_true", help="regenerate files that exist")
    gen.add_argument("--jobs", type=int, default=jobs)
    gen.set_defaults(func=cmd_generate)

    chk = sub.add_parser("check", help="check every file and rewrite FORMATS.md")
    chk.add_argument("--only")
    chk.add_argument("--jobs", type=int, default=jobs)
    chk.set_defaults(func=cmd_check)

    ver = sub.add_parser("verify", help="fail when FORMATS.md does not match the results")
    ver.add_argument("--jobs", type=int, default=jobs)
    ver.set_defaults(func=cmd_verify)

    sub.add_parser("bench", help="print the decode speed from the last check").set_defaults(func=cmd_bench)

    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
