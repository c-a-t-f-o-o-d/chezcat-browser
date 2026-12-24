"""Record the minimum performance baseline on original local documents.

    python tools/measure_baseline.py --executable ChezCat.exe --output numbers.json

The parse, style, layout, paint and pointer times come from probes built with
the release profile. The script, timer and memory numbers come from the given
release executable, whose page clock has steps of one millisecond. No network is used. The default session lasts ten minutes.
"""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
PROBES = "layout::baseline_probes::"

ALLOCATION_PAGE = """<!doctype html><title>Allocation</title><p id=out>none</p><script>
var keep = [], count = 0, spent = 0, out = document.getElementById('out');
function work() {
  var start = performance.now();
  try { for (var i = 0; i < 20000; i++) { keep.push({ n: count }); count++; } }
  finally { spent += performance.now() - start; out.textContent = 'RESULT ' + count + ' ' + Math.round(spent * 1000); }
  setTimeout(work, 0);
}
setTimeout(work, 0);
</script>"""

WAKE_PAGE = """<!doctype html><title>Wake</title><p id=out>none</p><script>
var late = [], due, out = document.getElementById('out');
function arm() { due = performance.now() + 20; setTimeout(tick, 20); }
function tick() {
  late.push(performance.now() - due);
  if (late.length < 100) { arm(); return; }
  late.sort(function (a, b) { return a - b; });
  out.textContent = 'RESULT ' + Math.round(late[50] * 1000) + ' ' + Math.round(late[95] * 1000) + ' ' + Math.round(late[99] * 1000);
}
arm();
</script>"""

SESSION_PAGE = """<!doctype html><title>Session</title><style>.on{color:#246}</style><p id=out>none</p><ul id=list></ul><script>
var turn = 0, out = document.getElementById('out'), list = document.getElementById('list');
for (var i = 0; i < 50; i++) { var item = document.createElement('li'); item.textContent = 'Item ' + i; list.appendChild(item); }
setInterval(function () {
  turn++;
  var data = [];
  for (var i = 0; i < 100; i++) data.push({ turn: turn, text: 'value ' + i });
  var item = list.children[turn % 50];
  item.textContent = 'Item ' + data[turn % 100].text;
  item.className = turn % 2 ? 'on' : '';
  out.textContent = 'RESULT ' + turn;
}, 100);
</script>"""


class MemoryCounters(ctypes.Structure):
    _fields_ = [("cb", ctypes.c_uint32), ("PageFaultCount", ctypes.c_uint32)] + [
        (name, ctypes.c_size_t) for name in (
            "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
            "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage")]


def memory(process):
    """Resident and private bytes of a child process that is still running."""
    query = ctypes.WinDLL("kernel32", use_last_error=True).K32GetProcessMemoryInfo
    query.argtypes = [ctypes.c_void_p, ctypes.POINTER(MemoryCounters), ctypes.c_uint32]
    counters = MemoryCounters(cb=ctypes.sizeof(MemoryCounters))
    if not query(int(process._handle), ctypes.byref(counters), counters.cb):
        raise OSError(ctypes.get_last_error(), "Cannot read process memory")
    return {"resident": counters.WorkingSetSize, "private": counters.PagefileUsage}


def run_page(executable, folder, name, page, waits, sample=None):
    """Run one page through the headless input script and return its RESULT."""
    source, script, output = folder / f"{name}.html", folder / f"{name}.txt", folder / name
    source.write_text(page, encoding="utf-8")
    script.write_text("".join(f"wait\t{wait}\n" for wait in waits), encoding="utf-8")
    process = subprocess.Popen([str(executable), str(source), "--dev-input-script", str(script),
                                "--dev-input-output", str(output)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    samples, start = [], time.monotonic()
    limit = sum(waits) / 1000 + 60
    while True:
        try:
            process.wait(timeout=sample or limit)
            break
        except subprocess.TimeoutExpired:
            if time.monotonic() - start > limit:
                process.kill()
                raise SystemExit(f"{name}: the page did not finish in time")
            samples.append({"seconds": round(time.monotonic() - start), **memory(process)})
    # The layout report has one line for each piece of text, usually a word.
    words = re.findall(r'text="([^"]*)"', (output / "final.layout.txt").read_text(encoding="utf-8")) if output.exists() else []
    found = re.search(r"RESULT ((?:\d+ ?)+)", " ".join(words))
    if process.returncode or not found:
        raise SystemExit(f"{name}: exit {process.returncode}, no result\n{process.stdout.read().decode(errors='replace')[-800:]}")
    activity = (output / "final.activity.txt").read_text(encoding="utf-8", errors="replace")
    errors = sorted(set(re.findall(r"JavaScript error[^\n]*", activity)))
    return [int(value) for value in found[1].split()], samples, errors


def build_probes(target):
    """Build the test program with the release profile and return its path."""
    command = ["cargo", "test", "--release", "--offline", "--locked", "--no-run", "--message-format=json"]
    environment = {**os.environ, "RUSTFLAGS": "--cfg chezcat_probes", "CARGO_TARGET_DIR": str(target)}
    built = subprocess.run(command, cwd=ROOT, env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8")
    if built.returncode:
        raise SystemExit(built.stderr[-2000:])
    artifacts = [json.loads(line) for line in built.stdout.splitlines() if line.startswith("{")]
    return next(item["executable"] for item in reversed(artifacts) if item.get("executable"))


def probe_numbers(program):
    names = subprocess.run([program, "--list"], capture_output=True, text=True, check=True).stdout
    numbers, facts = {}, []
    for name in re.findall(rf"^({PROBES}\w+): test$", names, re.M):
        # One probe at a time: a second busy thread would change the times.
        run = subprocess.run([program, "--exact", name, "--nocapture", "--test-threads=1"], capture_output=True, text=True, encoding="utf-8", errors="replace")
        if run.returncode:
            raise SystemExit(f"{name} failed\n{(run.stdout + run.stderr)[-1500:]}")
        for key, middle, low, high in re.findall(r"MEASURE (\S+) (\S+) (\S+) (\S+) ms", run.stdout):
            numbers[key + "_ms"] = {"median": float(middle), "lowest": float(low), "highest": float(high)}
        facts += re.findall(r"FACT ([^\n]+)", run.stdout)
    return numbers, facts


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--executable", type=Path, required=True, help="release build of the browser")
    parser.add_argument("--output", type=Path, required=True, help="JSON file for the numbers")
    parser.add_argument("--target-dir", type=Path, default=Path(tempfile.gettempdir()) / "chezcat-baseline-target")
    parser.add_argument("--probe-program", type=Path, help="use this probe build instead of building one")
    parser.add_argument("--session-seconds", type=int, default=600, choices=range(10, 601), metavar="10..600")
    parser.add_argument("--only", choices=("probes", "pages"), help="record one half; the halves do not depend on each other")
    options = parser.parse_args()
    executable = options.executable.resolve(strict=True)
    record = {"schema": 1, "recorded_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
              "machine": {"system": platform.platform(), "processor": platform.processor(), "logical_processors": os.cpu_count()},
              "executable_sha256": hashlib.sha256(executable.read_bytes()).hexdigest(), "numbers": {}, "facts": []}
    if options.only != "pages":
        program = options.probe_program or build_probes(options.target_dir)
        record["numbers"], record["facts"] = probe_numbers(str(program))
    if options.only != "probes":
        with tempfile.TemporaryDirectory(prefix="chezcat-baseline-") as name:
            folder, numbers = Path(name), record["numbers"]
            (late, high, highest), _, _ = run_page(executable, folder, "wake", WAKE_PAGE, [8000])
            numbers["timer_wake_latency_ms"] = {"median": late / 1000, "p95": high / 1000, "highest": highest / 1000}
            (count, spent), _, errors = run_page(executable, folder, "allocation", ALLOCATION_PAGE, [10000] * 3)
            numbers["script_allocation"] = {"objects": count, "script_ms": spent / 1000,
                "objects_per_ms": round(count / max(spent / 1000, 0.001), 1), "stopped_by": errors[:3]}
            waits = [10000] * (options.session_seconds // 10)
            (turns,), samples, _ = run_page(executable, folder, "session", SESSION_PAGE, waits, sample=min(30, options.session_seconds / 3))
            numbers["session_memory_bytes"] = {"seconds": options.session_seconds, "timer_turns": turns, "last": samples[-1], "samples": samples}
    options.output.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: value if "samples" not in value else {k: v for k, v in value.items() if k != "samples"}
                      for key, value in record["numbers"].items()}, indent=2))


if __name__ == "__main__":
    sys.exit(main())
