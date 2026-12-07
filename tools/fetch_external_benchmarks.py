#!/usr/bin/env python3
"""Fetch external agent benchmarks into datasets_extra/external (git-ignored).

Currently supports:
  swe-bench-lite  (HF datasets-server, 300 instances)
  tau-bench       (GitHub clone, pinned commit)
  terminal-bench  (GitHub clone, large ~145MB)

Usage:
  python3 tools/fetch_external_benchmarks.py --which swe,tau
  python3 tools/fetch_external_benchmarks.py --which all --out datasets_extra/external

Outputs a `manifest.json` with source URLs, revisions and SHA256 of each file.
These raw artifacts are NOT benchmark scores: running them requires the official
Docker images / harness and a valid model endpoint.
"""
import argparse
import hashlib
import json
import os
import subprocess
import urllib.request

SWE_DATASET = "princeton-nlp/SWE-bench_Lite"
SWE_REVISION = "6ec7bb89b9342f664a54a6e0a6ea6501d3437cc2"
TAU_REPO = "https://github.com/sierra-research/tau-bench"
TAU_COMMIT = "59a200c"
TB_REPO = "https://github.com/harbor-framework/terminal-bench-1"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch_swe(out):
    rows = []
    for offset in range(0, 300, 100):
        url = (f"https://datasets-server.huggingface.co/rows?dataset="
               f"{SWE_DATASET.replace('/', '%2F')}&config=default&split=test"
               f"&offset={offset}&length=100")
        with urllib.request.urlopen(url, timeout=120) as resp:
            data = json.load(resp)
        rows.extend(r["row"] for r in data["rows"])
    path = os.path.join(out, "swe_bench_lite.jsonl")
    with open(path, "w", encoding="utf-8") as fh:
        for row in rows:
            rec = {
                "id": row["instance_id"],
                "repo": row["repo"],
                "base_commit": row["base_commit"],
                "problem_statement": row["problem_statement"],
                "gold_patch": row["patch"],
                "test_patch": row["test_patch"],
                "fail_to_pass": row.get("FAIL_TO_PASS"),
                "pass_to_pass": row.get("PASS_TO_PASS"),
                "environment_setup_commit": row.get("environment_setup_commit"),
                "created_at": row.get("created_at"),
                "metadata": {
                    "source_dataset": SWE_DATASET,
                    "source_revision": SWE_REVISION,
                    "license": "MIT (SWE-bench repo)",
                    "official_metric": "resolved (FAIL_TO_PASS + PASS_TO_PASS tests)",
                },
            }
            fh.write(json.dumps(rec, ensure_ascii=False) + "\n")
    return {"path": path, "count": len(rows), "sha256": sha256(path),
            "source": f"https://huggingface.co/datasets/{SWE_DATASET}",
            "revision": SWE_REVISION}


def clone(repo, dest, commit=None):
    if os.path.isdir(os.path.join(dest, ".git")):
        return subprocess.check_output(["git", "-C", dest, "rev-parse", "--short", "HEAD"],
                                       text=True).strip()
    subprocess.check_call(["git", "clone", "--depth", "1", "-q", repo, dest])
    if commit:
        try:
            subprocess.check_call(["git", "-C", dest, "fetch", "-q", "--depth", "1",
                                   "origin", commit])
            subprocess.check_call(["git", "-C", dest, "checkout", "-q", commit])
        except subprocess.CalledProcessError:
            pass
    return subprocess.check_output(["git", "-C", dest, "rev-parse", "--short", "HEAD"],
                                   text=True).strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--which", default="swe,tau")
    ap.add_argument("--out", default="datasets_extra/external")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    which = {w.strip() for w in args.which.split(",") if w.strip()}
    manifest = {"out": args.out, "artifacts": {}}

    if "swe" in which or "all" in which:
        print("fetching SWE-bench Lite ...")
        manifest["artifacts"]["swe_bench_lite"] = fetch_swe(args.out)
        print("  ", manifest["artifacts"]["swe_bench_lite"]["count"], "instances")

    if "tau" in which or "all" in which:
        print("cloning tau-bench ...")
        dest = os.path.join(args.out, "tau-bench")
        rev = clone(TAU_REPO, dest, TAU_COMMIT)
        manifest["artifacts"]["tau_bench"] = {"path": dest, "revision": rev,
                                              "source": TAU_REPO}

    if "terminal" in which or "all" in which:
        print("cloning terminal-bench (large) ...")
        dest = os.path.join(args.out, "terminal-bench")
        rev = clone(TB_REPO, dest)
        manifest["artifacts"]["terminal_bench"] = {"path": dest, "revision": rev,
                                                   "source": TB_REPO}

    with open(os.path.join(args.out, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, ensure_ascii=False, indent=2)
    print("written:", os.path.join(args.out, "manifest.json"))
    print("NOTE: raw data only; scoring needs official Docker images/harness + a valid model key.")


if __name__ == "__main__":
    main()
