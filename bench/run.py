"""Benchmark every .dta reader in R and TypeScript, check that they
agree, and write bench/RESULTS.md, bench/results/files.md (every file)
and the README's summary table.

    python bench/run.py [--family F ...] [--file KEY ...] [--report]

Run it from the repository root; any Python 3 will do (the driver uses
only the standard library). It needs R with dtaparser, haven,
readstata13, digest, and jsonlite; Node with js/ built and bench/node/
installed.

Files (never committed):
  synthetic  long, wide, groups and long_114/117/119 in BENCH_DIR
             (bench/make_large.R, bench/make_release_variants.py)
  nsfg       every .dta in NSFG_DIR (bench/nsfg/make.py)
  dhs        <survey>/{wm,bh}.dta under DTA_DHS_DIR for the five surveys in
             DHS_SURVEYS, read only (ADR 0013)

Tasks: 1 full read; 2 a full read and then one pass over every value
(R only); 3 five named columns; 4 a 1,000-row window from the middle; 5
metadata only; 6 write what was read (timing the write alone).
dtaparser's full read returns string columns whose R strings are made
when first used (ADR 0010), so task 1 leaves that work out for it; task
2 includes it. The pass counts each string's characters and sums the
numbers and missing values. TypeScript's readers make every string
inside the read, so task 2 is not run there.

Method: each file is read once first (page cache warm). Files over
100 MB: a fresh process per run under /usr/bin/time -l, median of five
(three over 1 GB). Smaller files: one process per task times a warm-up
call, then up to 20 calls (stopping after 60 s once three ran; a warm-up
over 60 s is the only run); peak RSS from one more fresh process with one
call (a warm-up over 60 s is that run). Every process has 20 minutes. A
reader that times out on a file is not run on that family's larger
files.

Every measurement is cached under --out (default
/private/tmp/claude-501/bench-out); delete a file there to run it again.
--report rebuilds RESULTS.md from the cache without running anything.
"""

import argparse
import json
import math
import os
import re
import signal
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "bench"
MB = 1e6
TIMEOUT = 20 * 60

LANGS = {
    "R": {
        "cmd": ["Rscript", "bench/cases/case.R"],
        "readers": {"ours": "dtaparser", "haven": "haven", "readstata13": "readstata13"},
        "oracle": "haven",
    },
    "TypeScript": {
        "cmd": ["node", "--expose-gc", "--max-old-space-size=32768", "bench/cases/case.mjs"],
        "readers": {"ours": "@jbearak/dta-parser", "statfmt": "@irbisadm/statfmt"},
        "oracle": "statfmt",
    },
}
TASKS = {1: "full read", 2: "read + every value", 3: "5 columns", 4: "1,000 rows", 5: "metadata", 6: "write"}
# Tasks run in only one language.
ONLY = {2: "R"}
# Tasks that read the whole file whatever is asked, per reader: skipped
# where that reader's full read timed out.
FULL_READS = {"statfmt": {2, 3, 6}}
FAMILIES = {"synthetic": "Synthetic", "nsfg": "NSFG (public use)", "dhs": "DHS"}
# One survey per DHS Program region, each near the median size of the
# local copies (ADR 0013).
DHS_SURVEYS = {
    "Senegal 2019": "Sub-Saharan Africa",
    "Turkey 2013": "North Africa, West Asia and Europe",
    "Tajikistan 2017": "Central Asia",
    "Myanmar 2016": "South and Southeast Asia",
    "Dominican Republic 2013": "Latin America and the Caribbean",
}


# ---------------------------------------------------------------- files

def find_files():
    files = []
    synth = Path(os.environ.get("BENCH_DIR", "/private/tmp/claude-501/bigbench"))
    for stem in ["long", "long_114", "long_117", "long_119", "wide", "groups"]:
        p = synth / f"{stem}.dta"
        if p.exists():
            files.append({"family": "synthetic", "key": stem, "path": p, "label": f"{stem}.dta"})
    nsfg = Path(os.environ.get("NSFG_DIR", "/private/tmp/claude-501/nsfg-dta"))
    for p in sorted(nsfg.glob("*.dta")):
        files.append({"family": "nsfg", "key": p.stem, "path": p, "label": p.stem})
    dhs = os.environ.get("DTA_DHS_DIR")
    if dhs:
        for survey, region in DHS_SURVEYS.items():
            for recode in ("wm", "bh"):
                p = Path(dhs) / survey / f"{recode}.dta"
                if p.exists():
                    key = "dhs-" + survey.lower().replace(" ", "-") + f"-{recode}"
                    files.append({"family": "dhs", "key": key, "path": p, "label": f"{survey} {recode}",
                                  "region": region})
    for f, meta in zip(files, read_metas([f["path"] for f in files])):
        names = meta["names"]
        f.update(size=f["path"].stat().st_size, nobs=meta["nobs"], nvars=len(names),
                 release=meta["release"], names=names)
        # Five columns spread over the file; a window from the middle.
        picks = sorted({round(k * (len(names) - 1) / 4) for k in range(5)})
        f["cols"] = [names[i] for i in picks]
        f["skip"] = meta["nobs"] // 2
        f["n"] = min(1000, meta["nobs"] - f["skip"])
    files.sort(key=lambda f: (list(FAMILIES).index(f["family"]), f["size"]))
    return files


META_R = """
paths <- readLines(file("stdin"))
metas <- lapply(paths, function(p) {
  m <- dtaparser::read_meta(p)
  list(release = m$release, nobs = m$nobs, names = I(m$variables$name))
})
cat(jsonlite::toJSON(metas, auto_unbox = TRUE, digits = NA))
"""


def read_metas(paths):
    """Each file's release, row count and variable names, for planning the
    cases: one R process asks dtaparser::read_meta() of every file."""
    if not paths:
        return []
    r = subprocess.run(["Rscript", "-e", META_R], input="\n".join(str(p) for p in paths) + "\n",
                       capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("reading the files' metadata in R failed:\n" + r.stderr[-2000:])
    metas = json.loads(r.stdout)
    for m in metas:
        m["nobs"] = int(m["nobs"])
    return metas


# ---------------------------------------------------------------- running

def launch(lang, reader, f, tasks, runs, out, timeout=TIMEOUT):
    """One process under /usr/bin/time -l: its JSON report, plus peak RSS
    and startup (seconds from spawn until its packages were loaded)."""
    report_path = out / f"tmp-{os.getpid()}.json"
    report_path.unlink(missing_ok=True)
    cmd = ["/usr/bin/time", "-l", *LANGS[lang]["cmd"], reader, str(f["path"]), str(report_path),
           tasks, str(runs), ",".join(f["cols"]), str(f["skip"]), str(f["n"])]
    spawn = time.time()
    p = subprocess.Popen(cmd, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                         start_new_session=True, errors="replace")
    try:
        _, err = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        return {"error": f"timed out after {timeout // 60} minutes", "timeout": True}
    rss = re.search(r"(\d+)\s+maximum resident set size", err)
    result = {"rss": int(rss.group(1)) / MB if rss else None, "wall": time.time() - spawn}
    if not report_path.exists():
        lines = [l for l in err.splitlines() if l.strip() and not re.match(r"\s+\d+\s+\w", l)
                 and "real" not in l and "OMP:" not in l]
        result["error"] = f"exit {p.returncode}: " + " | ".join(lines[-3:])[-500:]
        return result
    report = json.loads(report_path.read_text())
    report_path.unlink()
    result.update(report)
    result["startup"] = report["loaded"] - spawn
    return result


def cached(path, make):
    if path.exists():
        return json.loads(path.read_text())
    value = make()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value))
    return value


def measure(lang, reader, f, task, out):
    """Times, peak RSS and startup of one task, by the size rule."""
    def task_entry(r):
        if "error" in r:
            return {"error": r["error"], "timeout": r.get("timeout", False)}
        e = r["tasks"][str(task)]
        if "error" in e:
            return {"error": e["error"]}
        for k in ("times", "cpu"):
            if k in e and not isinstance(e[k], list):
                e[k] = [e[k]]
        return e

    if f["size"] > 100 * MB:
        runs = 3 if f["size"] > 1000 * MB else 5
        m = {"mode": "fresh", "times": [], "cpu": [], "rss": [], "startup": [], "rss_loaded": []}
        for _ in range(runs):
            r = launch(lang, reader, f, str(task), 1, out)
            e = task_entry(r)
            if "error" in e:
                m.update(e, rss_at_error=r.get("rss"))
                break
            m["times"] += e["times"]
            m["cpu"] += e.get("cpu", [])
            m["rss"].append(r["rss"])
            m["startup"].append(r["startup"])
            m["rss_loaded"].append(r.get("rss_loaded"))
            m["checksum"] = e.get("checksum")
            m["version"] = r["version"]
        return m
    r = launch(lang, reader, f, str(task), 20, out)
    e = task_entry(r)
    if "error" in e:
        return {"mode": "loop", **e}
    m = {"mode": "loop", "times": e["times"], "cpu": e.get("cpu", []), "first": e.get("first"),
         "startup": [r["startup"]], "rss_loaded": [r.get("rss_loaded")],
         "checksum": e.get("checksum"), "version": r["version"]}
    if e.get("first") is not None and e["times"] == [e["first"]]:
        # One call over 60 s made that process a fresh single run already.
        m["rss"] = [r["rss"]]
        return m
    fresh = launch(lang, reader, f, str(task), 1, out)
    m["rss"] = [fresh["rss"]] if "error" not in task_entry(fresh) else []
    return m


def tasks_of(lang):
    return [t for t in TASKS if ONLY.get(t, lang) == lang]


def run_all(files, out, chosen=None):
    """Measure and check every reader on `files`, or only the (language,
    reader) pairs in `chosen`."""
    slow = set()  # (family, lang, reader) that timed out on a smaller file
    for f in files:
        print(f"{f['family']} {f['label']}: {f['size'] / MB:,.0f} MB", flush=True)
        with open(f["path"], "rb") as fh:  # warm the page cache
            while fh.read(1 << 24):
                pass
        for lang, spec in LANGS.items():
            for reader in spec["readers"]:
                if chosen is not None and (lang, reader) not in chosen:
                    continue
                base = out / "raw" / f["key"] / f"{lang}-{reader}"
                if (f["family"], lang, reader) in slow:
                    for task in tasks_of(lang):
                        cached(base / f"{task}.json", lambda: {"error": "not run: timed out on a smaller file",
                                                               "skipped": True})
                    continue
                full_timed_out = False
                for task in tasks_of(lang):
                    def make():
                        if full_timed_out and task in FULL_READS.get(reader, {2, 6}):
                            return {"error": "not run: the full read timed out", "skipped": True}
                        t = time.time()
                        m = measure(lang, reader, f, task, out)
                        result = m["error"][:120] if "error" in m else f"{statistics.median(m['times']):.4g} s"
                        print(f"  {lang} {reader} task {task}: {result} ({time.time() - t:.0f} s)", flush=True)
                        return m
                    m = cached(base / f"{task}.json", make)
                    if task == 1 and m.get("timeout"):
                        full_timed_out = True
                        slow.add((f["family"], lang, reader))
                if full_timed_out:
                    cached(base / "check.json", lambda: {"error": "not run: the full read timed out"})
                    continue

                def check():
                    r = launch(lang, reader, f, "check", 1, out, timeout=3 * TIMEOUT)
                    return r.get("check") or {"error": r.get("error")}
                cached(base / "check.json", check)


# ---------------------------------------------------------------- correctness

def same_storage(a, b):
    if a == b:
        return True
    # Some readers say only "str" for strN.
    return (a == "str" and b.startswith("str") and b != "strL") or (b == "str" and a.startswith("str") and a != "strL")


def compare_frames(a, b, names):
    """Disagreements between two canonical frames, as (where, kind)."""
    if a["nrows"] != b["nrows"]:
        return [("all", f"rows {a['nrows']} vs {b['nrows']}")]
    if len(a["columns"]) != len(b["columns"]):
        return [("all", f"columns {len(a['columns'])} vs {len(b['columns'])}")]
    out = []
    for i, (x, y) in enumerate(zip(a["columns"], b["columns"])):
        if x["kind"] != y["kind"]:
            out.append((names(i), f"kind {x['kind']} vs {y['kind']}"))
        elif x["hash"] != y["hash"]:
            out.append((names(i), "values"))
        elif x.get("codes") and y.get("codes") and x["codes"] != y["codes"]:
            out.append((names(i), "missing codes"))
    return out


def compare_meta(a, b, names):
    out = []
    if a.get("label") is not None and b.get("label") is not None and a["label"] != b["label"]:
        out.append(("data", "data label"))
    if len(a["columns"]) != len(b["columns"]):
        return out + [("all", f"columns {len(a['columns'])} vs {len(b['columns'])}")]
    for i, (x, y) in enumerate(zip(a["columns"], b["columns"])):
        for field in ("name", "storage", "format", "label", "value_labels"):
            u, v = x.get(field), y.get(field)
            if u is None or v is None:
                continue
            if field == "storage" and same_storage(u, v):
                continue
            if u != v:
                out.append((names(i), field.replace("_", " ")))
    return out


def error_of(check, part, who):
    if "error" in check:
        return f"{who}: {check['error']}"
    if part is None:
        return f"{who}: not checked"
    if "error" in part:
        return f"{who}: {part['error']}"
    return None


def correctness(f, lang, out):
    """For one file and language: findings as (reader, item, status, details)."""
    spec = LANGS[lang]
    checks = {r: json.loads((out / "raw" / f["key"] / f"{lang}-{r}" / "check.json").read_text())
              for r in spec["readers"]
              if (out / "raw" / f["key"] / f"{lang}-{r}" / "check.json").exists()}
    private = f["family"] == "dhs"

    def namer(selected):
        if private:  # DHS: positions only (ADR 0013)
            return lambda i: f"column {f['names'].index(selected[i]) + 1}" if selected else f"column {i + 1}"
        return lambda i: selected[i] if selected and i < len(selected) else f"column {i + 1}"

    window_names = namer(f["names"])
    five_names = namer(f["cols"])
    findings = []
    ours = checks.get("ours", {})
    for reader in spec["readers"]:
        if reader == "ours" or reader not in checks:
            continue
        other = checks[reader]
        for item, names in (("full", window_names), ("five", five_names), ("window", window_names), ("meta", window_names)):
            a, b = ours.get(item), other.get(item)
            err = error_of(ours, a, "ours") or error_of(other, b, spec["readers"][reader])
            if err:
                findings.append((reader, item, "not compared", err))
                continue
            diffs = compare_meta(a, b, names) if item == "meta" else compare_frames(a, b, names)
            findings.append((reader, item, "agree" if not diffs else "differ", diffs))
        a, b = ours.get("checksum"), other.get("checksum")
        if a and b and "error" not in a and "error" not in b:
            ok = (abs(a["sum"] - b["sum"]) <= 1e-9 * max(a["abs"], 1) and a["missing"] == b["missing"]
                  and a["length"] == b["length"])
            diffs = [] if ok else [("all", k) for k in ("sum", "missing", "length")
                                   if (abs(a[k] - b[k]) > 1e-9 * max(a["abs"], 1) if k == "sum" else a[k] != b[k])]
            findings.append((reader, "sums", "agree" if ok else "differ", diffs))
    # Written files, re-read by the language's open-source reader, against
    # that reader's read of the source.
    oracle = checks.get(spec["oracle"], {})
    for reader in spec["readers"]:
        w = checks.get(reader, {}).get("write")
        if not w:
            continue
        if "error" in w or "full" not in oracle or "error" in oracle.get("full", {"error": 1}):
            findings.append((reader, "write", "not compared", w.get("error") or "no source read"))
            continue
        diffs = compare_frames(w["data"], oracle["full"], window_names)
        if "meta" in oracle and "error" not in oracle["meta"] and "error" not in w["meta"]:
            diffs += compare_meta(w["meta"], oracle["meta"], window_names)
        findings.append((reader, "write", "agree" if not diffs else "differ", diffs))
    return findings


# ---------------------------------------------------------------- report

def load(out, f, lang, reader, task):
    p = out / "raw" / f["key"] / f"{lang}-{reader}" / f"{task}.json"
    return json.loads(p.read_text()) if p.exists() else None


def med(xs):
    xs = [x for x in xs or [] if x is not None]
    return statistics.median(xs) if xs else None


def fmt_s(x):
    if x is None:
        return "–"
    return f"{x:.3g}" if x < 100 else f"{x:.0f}"


def fmt_mb(x):
    return "–" if x is None else f"{x:,.0f}"


def stats(m):
    """A measurement's median wall seconds, CPU seconds and peak RSS (MB),
    or None for each it lacks."""
    if m is None or "error" in m:
        return None, None, None
    return med(m["times"]), med(m.get("cpu")), med(m["rss"])


def status(m):
    """Why a measurement has no numbers, in a word or two."""
    if m is None or "error" not in m:
        return "–"
    if m.get("skipped"):
        return "skipped"
    if m.get("timeout"):
        return "timeout"
    msg = m["error"]
    if re.match(r"\w+ has no (writer|metadata)", msg):
        return "no API"
    return "out of memory" if re.search(r"memory|heap|OOM|alloc", msg, re.I) else "error"


def geomean(xs):
    xs = [x for x in xs if x and x > 0]
    return math.exp(sum(math.log(x) for x in xs) / len(xs)) if xs else None


def versions(out, files):
    found = {}
    for f in files:
        for lang, spec in LANGS.items():
            for reader in spec["readers"]:
                for task in tasks_of(lang):
                    m = load(out, f, lang, reader, task)
                    if m and m.get("version"):
                        found[(lang, reader)] = m["version"]
    return found


def runtime_versions():
    def first_line(cmd, pattern=None):
        try:
            text = subprocess.run(cmd, capture_output=True, text=True, timeout=60).stdout
        except Exception:
            return "?"
        m = re.search(pattern, text) if pattern else None
        return m.group(1) if m else text.strip().splitlines()[0] if text.strip() else "?"
    return {
        "R": first_line(["Rscript", "-e", "cat(format(getRversion()))"]),
        "Node": first_line(["node", "--version"]),
    }


def machine():
    def sysctl(name):
        try:
            return subprocess.run(["sysctl", "-n", name], capture_output=True, text=True).stdout.strip()
        except Exception:
            return ""
    cpu = sysctl("machdep.cpu.brand_string") or "Apple M4 Max"
    mem = sysctl("hw.memsize")
    mem = f"{int(mem) / 2**30:.0f} GB" if mem.isdigit() else "128 GB"
    os_version = subprocess.run(["sw_vers", "-productVersion"], capture_output=True, text=True).stdout.strip()
    return f"{cpu}, {mem}, macOS {os_version}"


MEASURES = {"wall": (0, "wall time"), "cpu": (1, "CPU time"), "rss": (2, "peak RSS")}


def ratio(fam_files, out, lang, reader, task, measure):
    """The geometric mean over the files of the reader's measure over
    ours, and counts of files left out by why."""
    i = MEASURES[measure][0]
    ratios, missing = [], {}
    for f in fam_files:
        m = load(out, f, lang, reader, task)
        theirs, ours = stats(m)[i], stats(load(out, f, lang, "ours", task))[i]
        # Rounded first: R's samples are differences of millisecond counts.
        if measure == "cpu" and lang == "R" and any(x is not None and round(x, 6) < 0.001 for x in (theirs, ours)):
            # R's proc.time() counts whole milliseconds.
            missing["under 1 ms"] = missing.get("under 1 ms", 0) + 1
            continue
        if theirs is None:
            if m is not None:
                why = {"skipped": "not run", "no API": "no API"}.get(status(m), "failed")
                missing[why] = missing.get(why, 0) + 1
            continue
        if ours:
            ratios.append(theirs / ours)
    return geomean(ratios), missing


def fmt_ratio(g, missing):
    text = "–" if not g else f"{g:.2g}×" if g < 100 else f"{g:,.0f}×"
    if missing:
        text += " (" + ", ".join(f"{n} {why}" for why, n in missing.items()) + ")"
    return text


def family_summary(fam_files, out, measure):
    """Per language and reader, by task: for ours the geometric mean of its
    measure over the files; for the others, of their measure over ours."""
    i = MEASURES[measure][0]
    rows = []
    for lang, spec in LANGS.items():
        for reader, name in spec["readers"].items():
            cells = []
            for task in TASKS:
                if task not in tasks_of(lang):
                    cells.append("–")
                elif reader == "ours":
                    g = geomean([stats(load(out, f, lang, "ours", task))[i] for f in fam_files])
                    cells.append("–" if not g else f"{fmt_mb(g)} MB" if measure == "rss" else f"{fmt_s(g)} s")
                else:
                    cells.append(fmt_ratio(*ratio(fam_files, out, lang, reader, task, measure)))
            rows.append(f"| {lang} | {name} | " + " | ".join(cells) + " |")
    head = "| language | reader | " + " | ".join(TASKS.values()) + " |"
    return "\n".join([head, "|---|---|" + "---|" * len(TASKS), *rows])


def readme_table(files, out):
    """The README's table: each other reader's wall time, CPU time and peak
    RSS over ours, for a full read, a full read and a pass over every
    value (R only), and five columns."""
    head = ("| other reader | full read: wall | CPU | peak RSS | read + every value: wall | CPU | peak RSS "
            "| 5 columns: wall | CPU | peak RSS |\n|---|---|---|---|---|---|---|---|---|---|")
    rows = []
    for lang, spec in LANGS.items():
        for reader, name in spec["readers"].items():
            if reader == "ours":
                continue
            cells = [fmt_ratio(*ratio(files, out, lang, reader, task, measure)) if task in tasks_of(lang) else "–"
                     for task in (1, 2, 3) for measure in MEASURES]
            rows.append(f"| {name} ({lang}) | " + " | ".join(cells) + " |")
    return head + "\n" + "\n".join(rows)


EXCEPTIONS = {"AttributeError", "TypeError", "ValueError", "KeyError", "IndexError", "OverflowError",
              "RuntimeError", "NotImplementedError", "UnicodeDecodeError", "RangeError"}


def error_kind(msg):
    """A DHS error as a fixed category: a reader's own message can quote
    a variable's name or a value, which ADR 0013 keeps out of reports."""
    low = msg.lower()
    # The harness's own fixed messages hold nothing from the file.
    for fixed in ("has no metadata", "has no writer", "no api"):
        if fixed in low:
            return "not supported by this reader"
    if "timed out" in low:
        return "timed out"
    if "memory" in low or "alloc" in low:
        return "out of memory"
    code = re.match(r"exit (-?\d+)", msg)
    if code:
        return f"exited with code {code.group(1)}"
    # Only a known exception name, and only where a message starts with it
    # (after the harness's "exit N: "), so nothing quoted from the file.
    kind = re.match(r"(?:exit -?\d+: )?(?:Error: )?(\w+)[:(]", msg)
    if kind and kind.group(1) in EXCEPTIONS:
        return f"failed with {kind.group(1)} (message withheld: DHS file)"
    return "failed (message withheld: DHS file)"


def detail_tables(fam_files, out, private):
    parts = []
    for lang, spec in LANGS.items():
        readers = list(spec["readers"])
        parts.append(f"### {lang}\n")
        parts.append("For each reader: median wall seconds, median CPU seconds (every thread, user and system) "
                     "and peak RSS in MB. The last two columns are ours: its process's RSS once the packages "
                     "were loaded, before any read, and its first (warm-up) call in seconds.\n")
        head = ("| file | task | " + " | ".join(f"{spec['readers'][r]}: wall | CPU | RSS" for r in readers)
                + " | ours: RSS loaded | ours: first call |")
        lines = [head, "|---|---|" + "---|---|---|" * len(readers) + "---|---|"]
        for f in fam_files:
            for task in tasks_of(lang):
                name = TASKS[task]
                cells = []
                for r in readers:
                    m = load(out, f, lang, r, task)
                    t, c, rss = stats(m)
                    cells += [status(m), "", ""] if t is None else [fmt_s(t), fmt_s(c), fmt_mb(rss)]
                o = load(out, f, lang, "ours", task) or {}
                lines.append(f"| {f['label']} | {name} | " + " | ".join(cells)
                             + f" | {fmt_mb(med(o.get('rss_loaded')))} | {fmt_s(o.get('first'))} |")
        parts.append("\n".join(lines) + "\n")
    errors = []
    for f in fam_files:
        for lang, spec in LANGS.items():
            for r in spec["readers"]:
                for task in tasks_of(lang):
                    m = load(out, f, lang, r, task)
                    if m and "error" in m and not m.get("skipped"):
                        msg = m["error"]
                        if private:
                            msg = error_kind(msg)
                        errors.append(f"- {f['label']}, {spec['readers'][r]}, {TASKS[task]}: {msg.strip()[:300]}")
    if errors:
        parts.append("### Errors\n\n" + "\n".join(sorted(set(errors))) + "\n")
    return "\n".join(parts)


def targets(files, out):
    """The plan's targets: ours fastest at a full read, and at a read and
    a pass over every value, on every NSFG and DHS file, and at five
    columns, 1,000 rows and metadata everywhere (5% tie band); peak RSS
    within 1.5x of the lowest. Returns (hits, misses)."""
    hits, misses = 0, []
    for f in files:
        for lang, spec in LANGS.items():
            for task in tasks_of(lang):
                speed = task in (3, 4, 5) or (task in (1, 2) and f["family"] in ("nsfg", "dhs"))
                om = load(out, f, lang, "ours", task)
                ot, _, orss = stats(om)
                others = [stats(load(out, f, lang, r, task)) for r in spec["readers"] if r != "ours"]
                if ot is None:
                    if om:
                        misses.append((lang, task, f, "speed", f"ours failed: {status(om)}"))
                    continue
                best = [o[0] for o in others if o[0] is not None]
                if speed and best:
                    if ot <= 1.05 * min(best):
                        hits += 1
                    else:
                        misses.append((lang, task, f, "speed", f"{fmt_s(ot)} s vs {fmt_s(min(best))} s"))
                rss = [o[2] for o in others if o[2] is not None]
                if rss and orss is not None:
                    if orss <= 1.5 * min(rss):
                        hits += 1
                    else:
                        misses.append((lang, task, f, "memory", f"{fmt_mb(orss)} MB vs {fmt_mb(min(rss))} MB"))
    return hits, misses


README_START, README_END = "<!-- bench table: start -->", "<!-- bench table: end -->"


def write_report(files, out):
    by_family = {fam: [f for f in files if f["family"] == fam] for fam in FAMILIES}
    vers = versions(out, files)
    rt = runtime_versions()
    notes = (BENCH / "results-notes.md").read_text() if (BENCH / "results-notes.md").exists() else ""
    lines = ["# Benchmark results", "",
             "Generated by `bench/run.py`; the findings section is written by hand from these numbers. "
             "Every file's numbers are in [results/files.md](results/files.md).", ""]
    lines += [notes.strip(), ""] if notes else []
    lines += ["## Method", "",
              f"Machine: {machine()}. R {rt['R']}, Node {rt['Node']}. "
              "Ours are this repository's packages as of the commit that adds these results.", "",
              "| language | reader | version | options |", "|---|---|---|---|"]
    options = {
        ("R", "ours"): "`dtaparser::read_dta()`; `read_meta()` for metadata; `save_dta()` to write",
        ("R", "haven"): "`read_dta()`; converts `%td`/`%tc` (no option not to); converted back for checks",
        ("R", "readstata13"): "`read.dta13(convert.factors = FALSE, convert.dates = FALSE)`; metadata reads one row (no metadata-only read)",
        ("TypeScript", "ours"): "`openDtaFile().readColumns()`; writing gives `writeDtaFile` the columns as read",
        ("TypeScript", "statfmt"): "`readDta(bytes)` on the whole file in memory; no column selection; metadata reads one row",
    }
    for lang, spec in LANGS.items():
        for reader, name in spec["readers"].items():
            lines.append(f"| {lang} | {name} | {vers.get((lang, reader), '?')} | {options[(lang, reader)]} |")
    method = (__doc__.split("Method: ")[1].split("Every measurement")[0]).replace("\n", " ").strip()
    lines += ["", method[0].upper() + method[1:], "",
              "Wall and CPU time run from asking for the file to having the result, after R or Node and the "
              "packages have loaded: the call to `read_dta()`, `read.dta13()` or `readColumns()`, and for "
              "statfmt also reading the file into memory, which `readDta()` needs, and for five columns "
              "picking them from its rows (writing: the write alone, after an untimed read). Read + every value "
              "(R only) times the read and then one pass over the result: the characters of every string "
              "(`nchar()`), and the sum and missing count of every numeric column. dtaparser returns string "
              "columns whose R strings are made when first used (ADR 0010), so its full read leaves that "
              "work out and this task includes it; haven and readstata13 make every string inside the read. "
              "TypeScript's readers make every string inside the read too, so the task is not run there. "
              "CPU time is every "
              "thread's, user and system, from `proc.time()` in R, which counts whole milliseconds, and "
              "`process.cpuUsage()` in Node; an R ratio leaves out files where either reader's CPU time was under "
              "1 ms, and says how many. Peak RSS "
              "is the whole process's, from `/usr/bin/time -l`, so it includes R or Node itself; "
              "[results/files.md](results/files.md) gives each process's RSS before its first read. Node "
              "runs with `--max-old-space-size=32768` so that its default heap limit is not what fails.", "",
              "Correctness, outside the timing: each reader's result is hashed per column (numbers as float64 "
              "with missing values as a mask, missing codes where the reader keeps `.a`–`.z`, strings as UTF-8), "
              "and ours is compared with each open-source reader in its language, on everything both expose; "
              "metadata (names, storage types, formats, variable labels, value labels, data label) likewise. "
              "Each writer's file is re-read by the language's open-source reader (haven, "
              "statfmt) and compared with that reader's read of the source. Per file, the total of every number "
              "agrees within 1e-9 × Σ|x|, and the count of missing values and the total length of the strings "
              "agree exactly.", ""]

    hits, misses = targets(files, out)
    lines += ["## Targets", "",
              "Ours fastest within its language at a full read, and in R at a full read and a pass over every "
              "value, on every NSFG and DHS file and at five columns, "
              "1,000 rows and metadata on every file (5% tie band), with peak RSS within 1.5× of the lowest.", "",
              f"{hits} checks met, {len(misses)} missed.", ""]
    if misses:
        groups = {}
        for lang, task, f, kind, text in misses:
            groups.setdefault((lang, task, kind), []).append(f"{f['label']} ({text})")
        lines += ["| language | task | kind | files missed (ours vs best other) |", "|---|---|---|---|"]
        for (lang, task, kind), items in sorted(groups.items()):
            shown = "; ".join(items[:6]) + (f"; and {len(items) - 6} more" if len(items) > 6 else "")
            lines.append(f"| {lang} | {TASKS[task]} | {kind} | {shown} |")
        lines.append("")

    detail = ["# Every file", "",
              "Generated by `bench/run.py`. The method is in [../RESULTS.md](../RESULTS.md#method).", ""]
    for fam, fam_files in by_family.items():
        if not fam_files:
            continue
        lines += [f"## {FAMILIES[fam]}", ""]
        region = fam == "dhs"
        lines += ["| file | " + ("region | " if region else "") + "release | MB | rows | variables |",
                  "|---|" + ("---|" if region else "") + "---|---|---|---|"]
        for f in fam_files:
            lines.append(f"| {f['label']} | " + (f"{f['region']} | " if region else "")
                         + f"{f['release']} | {f['size'] / MB:,.0f} | {f['nobs']:,} | {f['nvars']:,} |")
        lines += ["", "For ours, the geometric mean over the files; for the others, the geometric mean of their "
                  "number over ours (above 1× means ours is faster, or uses less).", ""]
        for measure, (_, title) in MEASURES.items():
            lines += [f"{title[0].upper() + title[1:]}:", "", family_summary(fam_files, out, measure), ""]
        detail += [f"## {FAMILIES[fam]}", "", detail_tables(fam_files, out, fam == "dhs")]

    lines += ["## Correctness", ""]
    lines += correctness_section(files, out)
    (BENCH / "RESULTS.md").write_text("\n".join(lines).rstrip() + "\n")
    (BENCH / "results").mkdir(exist_ok=True)
    (BENCH / "results" / "files.md").write_text("\n".join(detail).rstrip() + "\n")

    surveys = by_family["nsfg"] + by_family["dhs"]
    readme = ROOT / "README.md"
    text = readme.read_text()
    if surveys and README_START in text and README_END in text:
        head, rest = text.split(README_START, 1)
        _, tail = rest.split(README_END, 1)
        # Files with a full read by ours in each language: what the table covers.
        def measured(fam):
            return sum(all(stats(load(out, f, lang, "ours", 1))[0] is not None for lang in LANGS)
                       for f in by_family[fam])
        n_nsfg, n_dhs = measured("nsfg"), measured("dhs")
        caption = (f"*Each other reader's number over ours: the geometric mean over the {n_nsfg} NSFG and "
                   f"{n_dhs} DHS files, so 10× means ten times as long, or ten times the memory. Ours is "
                   "dtaparser in R and @jbearak/dta-parser in TypeScript. Times are of the read call alone, except "
                   "for read + every value, which adds one pass over every value (R only). dtaparser makes a "
                   "column's R strings when they are first used, so its full read leaves that work out and the "
                   "second set of columns includes it. "
                   "peak RSS is the whole process's. R's CPU time counts whole milliseconds, so files under "
                   "1 ms are left out and counted. Every file is in "
                   "[bench/results/files.md](bench/results/files.md).*")
        readme.write_text(head + README_START + "\n" + readme_table(surveys, out) + "\n\n" + caption + "\n"
                          + README_END + tail)


def correctness_section(files, out):
    lines = []
    for fam in FAMILIES:
        fam_files = [f for f in files if f["family"] == fam]
        if not fam_files:
            continue
        tally, details = {}, []
        for f in fam_files:
            for lang, spec in LANGS.items():
                for reader, item, status, info in correctness(f, lang, out):
                    key = (lang, spec["readers"][reader], item)
                    tally.setdefault(key, {"agree": 0, "differ": 0, "not compared": 0})[status] += 1
                    if status == "differ":
                        kinds = {}
                        for where, kind in info:
                            kinds.setdefault(kind, []).append(where)
                        text = "; ".join(f"{k}: {', '.join(v[:5])}{' …' if len(v) > 5 else ''} ({len(v)})"
                                         for k, v in kinds.items())
                        details.append(f"- {f['label']}, {lang}, {spec['readers'][reader]}, {item}: {text}")
                    elif status == "not compared":
                        msg = info if isinstance(info, str) else ""
                        if fam == "dhs":
                            msg = error_kind(msg)
                        details.append(f"- {f['label']}, {lang}, {spec['readers'][reader]}, {item}: not compared ({msg.strip()[:200]})")
        lines += [f"### {FAMILIES[fam]}", "",
                  "Ours against each reader (write: each writer's file re-read by the open-source reader). "
                  "Counts are files.", "",
                  "| language | reader | what | agree | differ | not compared |", "|---|---|---|---|---|---|"]
        for (lang, name, item), c in tally.items():
            lines.append(f"| {lang} | {name} | {item} | {c['agree']} | {c['differ']} | {c['not compared']} |")
        lines.append("")
        if details:
            if fam == "dhs":
                lines.append("DHS disagreements by column position and kind only (ADR 0013).\n")
            lines += details + [""]
    return lines


def pick_readers(names):
    """--readers: "ours" for ours in every language, or Language-reader
    pairs such as R-ours."""
    chosen = set()
    for name in names:
        for lang, spec in LANGS.items():
            for reader in spec["readers"]:
                if name in (reader, f"{lang}-{reader}"):
                    chosen.add((lang, reader))
    if not chosen:
        sys.exit(f"--readers: no reader called {' or '.join(names)}")
    return chosen


def installed_versions():
    """The other readers' installed versions, asked of each language."""
    found = {}
    r = subprocess.run(["Rscript", "-e", 'for (p in c("haven", "readstata13")) cat(p, format(packageVersion(p)), "\\n")'],
                       capture_output=True, text=True).stdout
    for line in r.splitlines():
        name, version = line.split()
        found[("R", name)] = version
    package = BENCH / "node" / "node_modules" / "@irbisadm" / "statfmt" / "package.json"
    found[("TypeScript", "statfmt")] = json.loads(package.read_text())["version"]
    return found


def check_versions(files, out):
    """Whether the cached measurements of the other readers were made with
    the versions installed now; prints any that were not."""
    cached_versions = versions(out, files)
    stale = [(k, v, cached_versions[k]) for k, v in installed_versions().items()
             if k in cached_versions and cached_versions[k] != v]
    for (lang, reader), now, then in stale:
        print(f"{lang} {reader}: measured with {then}, installed now {now}; not re-run", flush=True)
    return not stale


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--family", nargs="*", choices=list(FAMILIES))
    ap.add_argument("--file", nargs="*", help="file keys, such as long or 2002_Male")
    ap.add_argument("--out", default="/private/tmp/claude-501/bench-out")
    ap.add_argument("--report", action="store_true", help="only rebuild RESULTS.md from the cache")
    ap.add_argument("--readers", nargs="*",
                    help="re-measure only these readers on the chosen files (ours, or pairs such as "
                         "R-ours), dropping their cached results first; the others' stay")
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    files = find_files()
    chosen = [f for f in files if (not args.family or f["family"] in args.family)
              and (not args.file or f["key"] in args.file)]
    readers = pick_readers(args.readers) if args.readers else None
    if readers and not args.report:
        check_versions(files, out)
        for f in chosen:
            for lang, reader in readers:
                for p in (out / "raw" / f["key"] / f"{lang}-{reader}").glob("*.json"):
                    p.unlink()
    if not args.report:
        start = time.time()
        run_all(chosen, out, readers)
        print(f"done in {(time.time() - start) / 3600:.2f} h", flush=True)
    sys.path.insert(0, str(BENCH))
    write_report(files, out)


if __name__ == "__main__":
    main()
