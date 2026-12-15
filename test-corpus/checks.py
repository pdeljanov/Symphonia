"""Runs symphonia-check on the corpus files and classifies the results."""

from __future__ import annotations

import json
import os
import resource
import subprocess
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent
FILES = ROOT / "files"
TOOLS_BIN = ROOT / "tools" / "bin"

CHECK_TIMEOUT_SECONDS = 180
CLOSE_SNR_DB = 60.0
SEEK_OK_SNR_DB = 40.0

REF_FFMPEG = "ffmpeg"
REF_FLAC = "flac"
REF_MPG123 = "mpg123"
REF_OGGDEC = "oggdec"

RESULT_EXACT = "exact"
RESULT_CLOSE = "close"
RESULT_LENGTH = "length differs"
RESULT_MISMATCH = "mismatch"
RESULT_UNSUPPORTED = "unsupported"
RESULT_ERROR = "error"
RESULT_PANIC = "panic"
RESULT_ORDER = [RESULT_EXACT, RESULT_CLOSE, RESULT_LENGTH, RESULT_MISMATCH, RESULT_UNSUPPORTED, RESULT_ERROR,
                RESULT_PANIC]
GOOD_RESULTS = {RESULT_EXACT, RESULT_CLOSE}

NATIVE_REFS: dict[tuple[str, str], str] = {
    ("flac", ".flac"): REF_FLAC,
    ("vorbis", ".ogg"): REF_OGGDEC,
    ("vorbis", ".oga"): REF_OGGDEC,
    ("mp3", ".mp3"): REF_MPG123,
    ("mp2", ".mp2"): REF_MPG123,
}


@dataclass
class Outcome:
    """One symphonia-check report, classified."""

    reference: str
    result: str
    report: dict[str, Any]
    snr_db: float | None = None
    detail: str = ""
    no_gapless: bool = False


@dataclass
class FileResult:
    group: str
    name: str
    size: int
    probe: dict[str, Any]
    ffmpeg_decodes: bool
    outcomes: list[Outcome] = field(default_factory=list)

    @property
    def primary(self) -> Outcome:
        return self.outcomes[0]


def no_core_dumps() -> None:
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def check_binary() -> Path:
    return Path(os.environ.get("SYMPHONIA_CHECK", ROOT.parent / "target" / "release" / "symphonia-check"))


def tool_env() -> dict[str, str]:
    env = dict(os.environ)
    env["PATH"] = f"{TOOLS_BIN}{os.pathsep}{env.get('PATH', '')}"
    return env


def parse_snr(value: Any) -> float | None:
    if value == "inf":
        return float("inf")
    if value == "-inf":
        return float("-inf")
    return None if value is None else float(value)


def classify(report: dict[str, Any]) -> tuple[str, float | None, str]:
    outcome = report.get("outcome")
    if outcome == "unsupported":
        return RESULT_UNSUPPORTED, None, report.get("error", "")
    if outcome != "compared":
        return RESULT_ERROR, None, report.get("error", "")

    snr = parse_snr(report.get("snr_db"))
    failed = report["failed_samples"]
    target_extra = report["target_unchecked_samples"]
    reference_extra = report["reference_unchecked_samples"]
    channels = max(report.get("channels") or 1, 1)

    if target_extra or reference_extra:
        detail = f"target {target_extra // channels:+d}, reference {reference_extra // channels:+d} frames"
        return (RESULT_LENGTH if failed == 0 else RESULT_MISMATCH), snr, detail
    if failed == 0:
        return RESULT_EXACT, snr, ""
    if snr is not None and snr >= CLOSE_SNR_DB:
        return RESULT_CLOSE, snr, ""
    return RESULT_MISMATCH, snr, ""


def run_report(path: Path, reference: str, no_gapless: bool) -> Outcome:
    cmd = [str(check_binary()), "--report", "--ref", reference] + (["--no-gapless"] if no_gapless else []) + [str(path)]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=CHECK_TIMEOUT_SECONDS, env=tool_env(),
                              preexec_fn=no_core_dumps)
    except subprocess.TimeoutExpired:
        return Outcome(reference, RESULT_ERROR, {}, detail="timeout", no_gapless=no_gapless)

    lines = [line for line in proc.stdout.splitlines() if line.startswith("{")]
    if proc.returncode != 0 or not lines:
        panic = next((line for line in proc.stderr.splitlines() if "panicked" in line), "")
        kind = RESULT_PANIC if proc.returncode in (101, -6, -11) else RESULT_ERROR
        return Outcome(reference, kind, {}, detail=panic or proc.stderr.strip()[:120], no_gapless=no_gapless)

    report = json.loads(lines[-1])
    result, snr, detail = classify(report)
    return Outcome(reference, result, report, snr, detail, no_gapless)


def ffprobe(path: Path) -> dict[str, Any]:
    cmd = ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries",
           "stream=codec_name,sample_rate,channels,bits_per_sample", "-of", "json", str(path)]
    # The static ffprobe 6.0.1 crashes on MPEG-TS, which only costs the comparison of the stream parameters.
    proc = subprocess.run(cmd, capture_output=True, text=True, env=tool_env(), preexec_fn=no_core_dumps)
    try:
        streams = json.loads(proc.stdout).get("streams", [])
    except json.JSONDecodeError:
        return {}
    return streams[0] if streams else {}


def ffmpeg_decodes(path: Path) -> bool:
    cmd = ["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:a:0", "-f", "null", "-"]
    try:
        proc = subprocess.run(cmd, capture_output=True, timeout=CHECK_TIMEOUT_SECONDS, env=tool_env(),
                              preexec_fn=no_core_dumps)
    except subprocess.TimeoutExpired:
        return False
    return proc.returncode == 0


def best_outcome(path: Path, reference: str) -> Outcome:
    outcome = run_report(path, reference, no_gapless=False)
    if outcome.result in GOOD_RESULTS or outcome.result in (RESULT_UNSUPPORTED, RESULT_PANIC):
        return outcome

    retry = run_report(path, reference, no_gapless=True)
    if RESULT_ORDER.index(retry.result) < RESULT_ORDER.index(outcome.result):
        return retry
    return outcome


def check_file(path: Path) -> FileResult:
    probe = ffprobe(path)
    result = FileResult(path.parent.name, path.name, path.stat().st_size, probe, ffmpeg_decodes(path))
    result.outcomes.append(best_outcome(path, REF_FFMPEG))

    native = NATIVE_REFS.get((probe.get("codec_name", ""), path.suffix))
    if native:
        result.outcomes.append(best_outcome(path, native))
    return result


def check_all(only: str | None, jobs: int) -> list[FileResult]:
    import re

    pattern = re.compile(only) if only else None
    files = sorted(p for p in FILES.rglob("*") if p.is_file() and (not pattern or pattern.search(str(p))))
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        return list(pool.map(check_file, files))
