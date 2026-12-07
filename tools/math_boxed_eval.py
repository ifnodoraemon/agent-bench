#!/usr/bin/env python3
"""Judge-independent deterministic "exact match" scoring for MATH-500.

The repo's full-suite harness evaluates MATH-500 (300 cases, category
``math_logic``, source_dataset ``HuggingFaceH4/MATH-500``) with an LLM judge.
That makes the headline number judge-dependent.  Official MATH-500 numbers are
usually reported as *exact match* against the reference answer.  This script
recomputes an exact-match metric directly from the stored model output:

  * extract the final answer from ``\\boxed{...}`` (last occurrence), with
    fallbacks for ``####``, "final answer is ...", and the last line;
  * normalize LaTeX (``\\frac``/``\\dfrac``/``\\tfrac``, ``\\sqrt``, ``\\pi``,
    ``\\left``/``\\right``, spacing macros, ``\\text{}`` wrappers, thousands
    separators, ``\\circ``...);
  * compare structurally, then numerically with 1e-6 tolerance (so ``0.5``,
    ``1/2`` and ``\\frac{1}{2}`` all match);
  * report per-case mismatches and extraction failures.

Reference answers come from the read-only dataset file
``datasets/foundation/math_math500.jsonl`` (fields ``id`` and
``reference_answer``), joined to ``case_results[].test_case_id`` in the
full-run JSON.  This script never writes into ``results/kimi-k3-full/``.

Usage:
    python3 tools/math_boxed_eval.py --self-test
    python3 tools/math_boxed_eval.py --results results/kimi-k3-full/eval_results_*.json \
        --out-json results/kimi-k3-verify/math500_exact_match.json \
        --out-md   results/kimi-k3-verify/math500_exact_match.md
"""

from __future__ import annotations

import argparse
import ast
import glob
import json
import math
import os
import re
import sys
from typing import Any, Optional

# --------------------------------------------------------------------------
# Answer extraction
# --------------------------------------------------------------------------

BOXED_RE = re.compile(r"\\boxed\s*\{")


def _brace_group(text: str, open_idx: int) -> tuple[Optional[str], Optional[int]]:
    """Return (content, index_after_closing_brace) for the brace starting at open_idx."""
    if open_idx >= len(text) or text[open_idx] != "{":
        return None, None
    depth = 0
    for i in range(open_idx, len(text)):
        c = text[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return text[open_idx + 1 : i], i + 1
    return None, None


def extract_boxed(text: str) -> Optional[str]:
    """Return the content of the *last* \\boxed{...} in text, if any."""
    if not text:
        return None
    found: list[str] = []
    for m in BOXED_RE.finditer(text):
        inner, _ = _brace_group(text, m.end() - 1)
        if inner is not None and inner.strip():
            found.append(inner.strip())
    if found:
        return found[-1]
    # \boxed 42 / \boxed(42) without braces (rare malformed output)
    m = re.search(r"\\boxed\s*([^\s{][^\n]{0,80})", text)
    if m:
        cand = m.group(1).strip()
        if cand:
            return cand
    return None


FALLBACK_PATTERNS = [
    # GSM8K-style marker
    re.compile(r"####\s*([^\n]+)"),
    # "the final answer is 42", "final answer: 42", "answer is $42$"
    re.compile(
        r"(?:final\s+answer|final\s+result|answer)\s*(?:is|:|=)\s*\$?\s*([^\n$.]+?)\$?[.\s]*$",
        re.IGNORECASE | re.MULTILINE,
    ),
]


def extract_answer(text: str) -> tuple[str, str]:
    """Extract final answer. Returns (answer_text, method).

    method in {"boxed", "fallback:####", "fallback:answer_phrase",
               "fallback:last_line", "none"}.
    """
    if not text:
        return "", "none"
    boxed = extract_boxed(text)
    if boxed:
        return boxed, "boxed"
    for pat in FALLBACK_PATTERNS:
        hits = pat.findall(text)
        if hits:
            cand = hits[-1].strip()
            cand = cand.strip("$").strip()
            if cand:
                label = "####" if "####" in pat.pattern else "answer_phrase"
                return cand, f"fallback:{label}"
    # last non-empty line, if it is short enough to plausibly be an answer
    lines = [ln.strip() for ln in text.strip().splitlines() if ln.strip()]
    if lines:
        last = lines[-1]
        last = re.sub(r"^(?:so\s+)?(?:the\s+)?(?:answer\s+is|answer:)\s*", "", last, flags=re.I)
        if 0 < len(last) <= 120 and re.search(r"[0-9a-zA-Z]", last):
            return last, "fallback:last_line"
    return "", "none"


# --------------------------------------------------------------------------
# LaTeX normalization
# --------------------------------------------------------------------------

_UNWRAP_CMDS = [
    "text", "mathrm", "mathbf", "mathit", "mathsf", "mathtt", "operatorname",
    "mbox", "textbf", "textit", "emph", "boxed",
]

_SPACING = [
    r"\!", r"\,", r"\;", r"\:", r"\ ", r"~",
    r"\quad", r"\qquad", r"\hspace", r"\hfill",
    r"\displaystyle", r"\textstyle", r"\scriptstyle",
]


def _parse_group(text: str, i: int) -> tuple[Optional[str], int]:
    """Parse a LaTeX argument at position i: either {..} or a single token."""
    if i >= len(text):
        return None, i
    if text[i] == "{":
        content, nxt = _brace_group(text, i)
        return content, (nxt if nxt is not None else i + 1)
    # single token: \command, or one character (with optional ^/_ suffix kept simple)
    j = i
    if text[j] == "\\":
        m = re.match(r"\\[a-zA-Z]+", text[j:])
        if m:
            return m.group(0), j + m.group(0).__len__()
        return text[j : j + 2], j + 2
    return text[j], j + 1


def _replace_frac(s: str) -> str:
    """Recursively convert \\frac{a}{b} (also \\frac a b) into ((a)/(b))."""
    out = []
    i = 0
    while True:
        m = re.compile(r"\\(?:d|t)?frac").search(s, i)
        if not m:
            out.append(s[i:])
            break
        out.append(s[i : m.start()])
        j = m.end()
        # skip optional spaces
        while j < len(s) and s[j] == " ":
            j += 1
        num, j = _parse_group(s, j)
        while j < len(s) and s[j] == " ":
            j += 1
        den, j = _parse_group(s, j)
        if num is None or den is None:
            out.append(s[m.start() : m.end()])
            i = m.end()
            continue
        num_n = _replace_frac(_simplify_cmds(num))
        den_n = _replace_frac(_simplify_cmds(den))
        # Mixed number: "15\frac{39}{40}" means 15 + 39/40, not 15 * 39/40.
        sofar = "".join(out)
        mixed = re.search(r"(\d+)$", sofar)
        if mixed and m.start() > 0 and s[m.start() - 1].isdigit():
            digit = mixed.group(1)
            out = [sofar[: mixed.start()]]
            out.append(f"(({digit})+({num_n})/({den_n}))")
        else:
            out.append(f"({num_n})/({den_n})")
        i = j
    return "".join(out)


def _replace_sqrt(s: str) -> str:
    """Convert \\sqrt{x} / \\sqrt[n]{x} (also \\sqrt x) into sqrt(x) / (x)**(1/(n))."""
    out = []
    i = 0
    pat = re.compile(r"\\sqrt")
    while True:
        m = pat.search(s, i)
        if not m:
            out.append(s[i:])
            break
        out.append(s[i : m.start()])
        j = m.end()
        index = None
        if j < len(s) and s[j] == "[":
            k = s.find("]", j)
            if k == -1:
                out.append(s[m.start() : m.end()])
                i = m.end()
                continue
            index = s[j + 1 : k]
            j = k + 1
        while j < len(s) and s[j] == " ":
            j += 1
        arg, j = _parse_group(s, j)
        if arg is None:
            out.append(s[m.start() : m.end()])
            i = m.end()
            continue
        arg_n = _replace_sqrt(_simplify_cmds(arg))
        if index is None:
            out.append(f"sqrt({arg_n})")
        else:
            out.append(f"({arg_n})**(1/({_simplify_cmds(index)}))")
        i = j
    return "".join(out)


def _simplify_cmds(s: str) -> str:
    s = s.replace("\\dfrac", "\\frac").replace("\\tfrac", "\\frac")
    s = s.replace("\\cdot", "*").replace("\\times", "*").replace("\\div", "/")
    s = s.replace("\\pi", "pi").replace("\\infty", "inf")
    s = s.replace("\\degree", "deg")
    s = re.sub(r"\^\s*\{?\s*\\circ\s*\}?", "deg", s)
    s = re.sub(r"\\circ", "deg", s)
    s = s.replace("\\%", "%")
    for cmd in _UNWRAP_CMDS:
        # unwrap \text{...} -> inner content (recursively, via brace groups)
        pat = re.compile(r"\\" + cmd + r"\s*\{")
        while True:
            m = pat.search(s)
            if not m:
                break
            inner, nxt = _brace_group(s, m.end() - 1)
            if inner is None:
                break
            # replace with the bare inner text (keeps 12^{\text{th}} -> 12^{th})
            s = s[: m.start()] + inner + s[(nxt or m.end()) :]
    # \mathbb{R} -> R
    s = re.sub(r"\\mathbb\s*\{\s*([A-Za-z])\s*\}", r"\1", s)
    s = re.sub(r"\\mathbb\s*([A-Za-z])", r"\1", s)
    s = s.replace("\\left", "").replace("\\right", "").replace("\\middle", "")
    # LaTeX row separator \\ -> '|' (must happen before the "\ " spacing macro,
    # otherwise the second backslash gets eaten), and the {,} thousands idiom.
    s = s.replace("\\\\", "|")
    s = s.replace("{,}", ",")
    for sp in _SPACING:
        s = s.replace(sp, "")
    # remove braces that only group (e.g. x^{2} handled below; leftover { } dropped)
    return s


def _strip_thousands(s: str) -> str:
    prev = None
    while prev != s:
        prev = s
        s = re.sub(r"(?<=\d),(?=\d{3}(?!\d))", "", s)
    return s


def _strip_assignment(s: str) -> str:
    """Drop a leading single-variable assignment: 'x = 5' -> '5', 'n=12' -> '12'."""
    m = re.match(r"^\s*[A-Za-z](?:_\{?[A-Za-z0-9]+\}?)?\s*=\s*(.+)$", s)
    if m:
        rhs = m.group(1).strip()
        if rhs:
            return rhs
    return s


def normalize_answer(ans: str) -> str:
    """Canonical string form used for deterministic comparison."""
    if ans is None:
        return ""
    s = str(ans).strip()
    s = s.strip("$").strip()
    s = s.strip()
    if s.endswith(".") and not re.search(r"\.\d", s[-2:] or ""):
        s = s[:-1]
    s = s.rstrip("。;")
    s = _simplify_cmds(s)
    s = _replace_frac(s)
    s = _replace_sqrt(s)
    s = _simplify_cmds(s)
    # exponent braces: x^{2} -> x^(2); x^2 left alone
    s = re.sub(r"\^\s*\{([^{}]*)\}", r"^(\1)", s)
    # subscripts: a_{n} -> a_n
    s = re.sub(r"_\s*\{([^{}]*)\}", r"_\1", s)
    s = s.replace("{", "(").replace("}", ")")
    s = _strip_thousands(s)
    s = s.replace(" ", "").replace("\t", "").replace("\n", "")
    s = s.replace("**", "^")  # sqrt index representation: (x)^(1/(3)) stays comparable
    s = s.lower()
    # tolerate trailing percent sign on either side
    s = s.rstrip("%")
    s = s.rstrip(".")
    s = _strip_assignment(s)
    # "x\in(3,4]" / "\lambda\in(3,4]" -> "(3,4]"
    s = re.sub(r"^(?:\\[a-zA-Z]+|[a-zA-Z](?:_[a-z0-9]+)?)\\in", "", s)
    # strip a trailing unit-ish 'deg' (34deg vs 34) only when followed by nothing else
    s = re.sub(r"deg$", "", s)
    # ordinal suffix: 12^{\text{th}} -> 12
    s = re.sub(r"\^\((?:th|st|nd|rd)\)", "", s)
    # tolerate trailing units such as "cm", "(square units)", "(dollars)" when a number matters
    s = re.sub(r"\((?:square |cubic )?(?:units?|cm|mm|km|m|ft|in|inches|feet|yards?|meters?|metres?|miles?|dollars?|cents?|gallons?|liters?|litres?|seconds?|minutes?|hours?|days?|years?|people|persons?|students?|trinkets?|ways?|degrees?|radians?|grade)\)$", "", s)
    s = re.sub(r"\((?:square|cubic) (?:units?)\)$", "", s)
    s = re.sub(r"(?<=\d)(?:cm|mm|km|ft|inches|units?|degrees?|radians?)$", "", s)
    # bare unit word glued to the number after space removal: "36miles", "78dollars"
    s = re.sub(
        r"(?<=[0-9\)])(?:square|cubic)?(?:units?|cm|mm|km|ft|in|inches|feet|yards?|meters?|metres?|miles?|dollars?|cents?|gallons?|liters?|litres?|seconds?|minutes?|hours?|days?|years?|people|persons?|students?|trinkets?|ways?|degrees?|radians?|grade|m"
        r"|inches?per(?:second|hour|minute|day)|feetpersecond|meters?persecond|miles?per(?:hour|second))$",
        "",
        s,
    )
    return s


# --------------------------------------------------------------------------
# Numeric equivalence (safe evaluator)
# --------------------------------------------------------------------------

_ALLOWED_NODES = (
    ast.Expression, ast.BinOp, ast.UnaryOp, ast.Constant, ast.Name, ast.Call,
    ast.Add, ast.Sub, ast.Mult, ast.Div, ast.Pow, ast.USub, ast.UAdd,
    ast.Load, ast.Mod,
)


class _SafeEvaluator:
    def __init__(self):
        self.names = {
            "pi": math.pi,
            "e": math.e,
            "inf": math.inf,
            "sqrt": math.sqrt,
            "cbrt": lambda x: math.copysign(abs(x) ** (1.0 / 3.0), x),
            "abs": abs,
        }

    def eval(self, expr: str) -> Optional[float]:
        py = expr.replace("^", "**")
        # bare 'sqrt2' produced by sloppy model output -> sqrt(2)
        py = re.sub(r"sqrt(\d)", r"sqrt(\1)", py)
        # implicit multiplication common in LaTeX-ish answers: 2sqrt(3), 2pi, (1)(2), 2(1+sqrt5)
        py = re.sub(r"(?<=\d)(?=(?:sqrt|cbrt|abs|pi|inf)\b)", "*", py)
        py = re.sub(r"(?<=\))(?=(?:sqrt|cbrt|abs|pi|inf)\b)", "*", py)
        py = re.sub(r"(?<=\))(?=\()", "*", py)
        py = re.sub(r"(?<=\d)(?=\()", "*", py)
        py = re.sub(r"(?<=\))(?=[a-zA-Z_])", "*", py)
        try:
            tree = ast.parse(py, mode="eval")
        except SyntaxError:
            return None
        for node in ast.walk(tree):
            if not isinstance(node, _ALLOWED_NODES):
                return None
            if isinstance(node, ast.Name) and node.id not in self.names:
                return None
            if isinstance(node, ast.Call):
                if not isinstance(node.func, ast.Name) or node.func.id not in self.names:
                    return None
        try:
            code = compile(tree, "<ans>", "eval")
            val = eval(code, {"__builtins__": {}}, dict(self.names))  # noqa: S307 - whitelisted
        except Exception:
            return None
        if isinstance(val, bool) or not isinstance(val, (int, float)):
            return None
        if isinstance(val, float) and (math.isnan(val) or math.isinf(val)):
            return None
        return float(val)


_EVALUATOR = _SafeEvaluator()


def numeric_value(ans: str) -> Optional[float]:
    norm = normalize_answer(ans)
    if not norm:
        return None
    # a bare fraction like "3/4" is fine; a tuple "(3,pi/2)" is rejected by AST walk via Name?
    # (comma -> Tuple node, not allowed) -> returns None.
    val = _EVALUATOR.eval(norm)
    return val


def _both_numeric(a: str, b: str) -> bool:
    va, vb = numeric_value(a), numeric_value(b)
    if va is None or vb is None:
        return False
    if math.isclose(va, vb, rel_tol=1e-6, abs_tol=1e-9):
        return True
    return False


def _symbolic_equal(a: str, b: str) -> bool:
    """Optional sympy-backed algebraic equivalence (e.g. 6r^2-4r-24 vs 6r^2+(-4)r+(-24)).

    Only used as a last resort for short alphabetic expressions. If sympy is not
    installed the deterministic score simply stays conservative.
    """
    try:
        import sympy  # type: ignore
    except ImportError:
        return False
    if not re.search(r"[a-zA-Z]", a + b):
        return False
    if not re.fullmatch(r"[0-9a-zA-Z\+\-\*/^().,_ ]+", a + b):
        return False
    if re.search(r"__|import|lambda|eval|exec|open|os|sys|file", a + b, re.IGNORECASE):
        return False

    def prep(x: str) -> str:
        x = x.replace("^", "**").replace("inf", "oo")
        x = re.sub(r"(?<=\d)(?=(?:sqrt|pi|oo|abs)\b)", "*", x)
        x = re.sub(r"(?<=\))(?=(?:sqrt|pi|oo|abs)\b)", "*", x)
        x = re.sub(r"(?<=\))(?=\()", "*", x)
        x = re.sub(r"(?<=\d)(?=\()", "*", x)
        x = re.sub(r"(?<=\))(?=[a-zA-Z_])", "*", x)
        x = re.sub(r"(?<=\d)(?=[a-zA-Z_])", "*", x)
        return x

    try:
        ea = sympy.sympify(prep(a))
        eb = sympy.sympify(prep(b))
        diff = sympy.simplify(ea - eb)
        if diff == 0:
            return True
        try:
            if abs(complex(diff.evalf())) < 1e-9:
                return True
        except Exception:
            pass
    except Exception:
        return False
    return False


# --------------------------------------------------------------------------
# Comparison
# --------------------------------------------------------------------------

_TEXT_CANON = {
    "no solution": "nosolution",
    "none": "nosolution",
    "no solutions": "nosolution",
    "does not exist": "dne",
    "undefined": "undefined",
    "infinitely many": "infmany",
    "infinitely many solutions": "infmany",
}


def canon_text(ans: str) -> str:
    norm = normalize_answer(ans)
    for k, v in _TEXT_CANON.items():
        if norm == k.replace(" ", ""):
            return v
    return norm


def _strip_outer_delims(s: str) -> str:
    """Strip matching outer brackets/parens repeatedly: '(3,(pi)/(2))' -> '3,(pi)/(2)'."""
    while len(s) >= 2 and s[0] in "([{" and s[-1] in ")]}":
        depth = 0
        balanced_outer = True
        for i, ch in enumerate(s):
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                depth -= 1
                if depth == 0 and i != len(s) - 1:
                    balanced_outer = False
                    break
        if not balanced_outer:
            break
        s = s[1:-1].strip()
    return s


def _split_top_level(s: str, seps: str = ",;") -> list[str]:
    """Split on separators that are not nested inside brackets/parens."""
    parts: list[str] = []
    cur: list[str] = []
    depth = 0
    for ch in s:
        if ch in "([{":
            depth += 1
            cur.append(ch)
        elif ch in ")]}":
            depth = max(0, depth - 1)
            cur.append(ch)
        elif ch in seps and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    parts.append("".join(cur))
    return [p.strip() for p in parts if p.strip()]


def _multiset_equal(a: list[str], b: list[str]) -> bool:
    """Order-insensitive comparison of answer parts (e.g. set notation)."""
    if len(a) != len(b):
        return False
    remaining = list(b)
    for item in a:
        for j, cand in enumerate(remaining):
            if answers_equal(item, cand):
                remaining.pop(j)
                break
        else:
            return False
    return not remaining


def answers_equal(reference: str, prediction: str) -> bool:
    """Deterministic equivalence between reference answer and extracted answer."""
    if prediction is None or str(prediction).strip() == "":
        return False
    ref = str(reference).strip()
    pred = str(prediction).strip()
    if not ref:
        return False
    if canon_text(ref) == canon_text(pred):
        return True
    ref_txt = canon_text(ref)
    pred_txt = canon_text(pred)
    # multi-part answers: tuples/points (order matters) or sets (order-insensitive)
    ref_core = _strip_outer_delims(ref_txt)
    pred_core = _strip_outer_delims(pred_txt)
    rp = _split_top_level(ref_core)
    pp = _split_top_level(pred_core)
    if (len(rp) > 1 or len(pp) > 1) and len(rp) == len(pp):
        if all(answers_equal(a, b) for a, b in zip(rp, pp)):
            return True
        if _multiset_equal(rp, pp):
            return True
    # "a or b" textual lists
    for sep in [" or ", "or"]:
        if sep in ref_txt and sep in pred_txt:
            rparts = [p for p in ref_txt.split(sep) if p.strip()]
            pparts = [p for p in pred_txt.split(sep) if p.strip()]
            if len(rparts) == len(pparts) and _multiset_equal(rparts, pparts):
                return True
    if _both_numeric(ref, pred):
        return True
    if _symbolic_equal(ref_core, pred_core):
        return True
    return False


# --------------------------------------------------------------------------
# Dataset / results IO
# --------------------------------------------------------------------------

def load_reference_answers(dataset_path: str, source_dataset: str) -> dict[str, dict]:
    refs: dict[str, dict] = {}
    with open(dataset_path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            row = json.loads(line)
            md = row.get("metadata") or {}
            src = md.get("source_dataset")
            if source_dataset and src != source_dataset:
                continue
            refs[row["id"]] = {
                "reference_answer": row.get("reference_answer"),
                "prompt": row.get("prompt"),
            }
    return refs


def pick_results_file(results_arg: str) -> str:
    if results_arg and "*" in results_arg:
        matches = sorted(glob.glob(results_arg))
        if not matches:
            raise SystemExit(f"no file matches {results_arg}")
        return matches[-1]
    if results_arg and os.path.isfile(results_arg):
        return results_arg
    candidates = sorted(glob.glob("results/kimi-k3-full/eval_results_*.json"))
    if not candidates:
        raise SystemExit("no results/kimi-k3-full/eval_results_*.json found")
    return candidates[-1]


def load_model_cases(results_path: str, model_id: Optional[str]) -> tuple[str, list[dict]]:
    with open(results_path, encoding="utf-8") as f:
        payload = json.load(f)
    if isinstance(payload, dict):
        payload = [payload]
    if not payload:
        raise SystemExit(f"{results_path} is empty")
    if model_id:
        for entry in payload:
            if entry.get("model_id") == model_id:
                return entry["model_id"], entry.get("case_results") or []
        raise SystemExit(f"model_id {model_id} not found in {results_path}")
    # default: the entry with the most cases
    entry = max(payload, key=lambda e: len(e.get("case_results") or []))
    return entry.get("model_id", "?"), entry.get("case_results") or []


# --------------------------------------------------------------------------
# Core scoring
# --------------------------------------------------------------------------

def score_cases(cases: list[dict], refs: dict[str, dict]) -> dict[str, Any]:
    rows: list[dict] = []
    seen: set[str] = set()
    for case in cases:
        cid = case.get("test_case_id") or ""
        if cid not in refs:
            continue
        seen.add(cid)
        output = case.get("model_output") or ""
        reasoning = case.get("reasoning_content") or ""
        err = case.get("error") or ""
        if not output.strip() and err:
            # Gateway/request failure: there is no model answer to score. Counting
            # this as "wrong" would silently contaminate the metric (e.g. a run
            # killed by quota exhaustion), so it is tracked separately.
            rows.append(
                {
                    "test_case_id": cid,
                    "difficulty": case.get("difficulty"),
                    "reference_answer": refs[cid]["reference_answer"],
                    "extracted_answer": "",
                    "extraction_method": "none",
                    "normalized_reference": normalize_answer(refs[cid]["reference_answer"]),
                    "normalized_prediction": "",
                    "exact_match": False,
                    "harness_passed": case.get("passed"),
                    "model_output_tail": "",
                    "error": err,
                    "request_error": True,
                }
            )
            continue
        extracted, method = extract_answer(output)
        if not extracted:
            # tolerate models that only box the answer inside reasoning_content
            extracted, method = extract_answer(reasoning)
            if extracted:
                method += "+reasoning"
        ref = refs[cid]["reference_answer"]
        passed = answers_equal(ref, extracted) if extracted else False
        rows.append(
            {
                "test_case_id": cid,
                "difficulty": case.get("difficulty"),
                "reference_answer": ref,
                "extracted_answer": extracted,
                "extraction_method": method,
                "normalized_reference": normalize_answer(ref),
                "normalized_prediction": normalize_answer(extracted),
                "exact_match": bool(passed),
                "harness_passed": case.get("passed"),
                "model_output_tail": (output or "")[-400:],
                "error": case.get("error"),
            }
        )
    missing_refs = sorted(set(refs) - seen)
    total = len(rows)
    valid = [r for r in rows if not r.get("request_error")]
    n_valid = len(valid)
    n_request_errors = total - n_valid
    matched = sum(1 for r in valid if r["exact_match"])
    extracted = sum(1 for r in valid if r["extracted_answer"])
    boxed = sum(1 for r in valid if r["extraction_method"].startswith("boxed"))
    judge_pass = sum(1 for r in valid if r["harness_passed"])
    both = sum(1 for r in valid if r["exact_match"] and r["harness_passed"])
    det_only = sum(1 for r in valid if r["exact_match"] and not r["harness_passed"])
    judge_only = sum(1 for r in valid if (not r["exact_match"]) and r["harness_passed"])
    neither = n_valid - both - det_only - judge_only
    error_breakdown: dict[str, int] = {}
    for r in rows:
        if r.get("request_error"):
            key = str(r["error"])[:70]
            error_breakdown[key] = error_breakdown.get(key, 0) + 1
    complete = n_request_errors == 0
    return {
        "n_total": total,
        "n_valid": n_valid,
        "n_request_errors": n_request_errors,
        "run_complete": complete,
        "n_matched": matched,
        "exact_match_pct": round(100.0 * matched / n_valid, 2) if n_valid else None,
        "exact_match_pct_of_all_cases": round(100.0 * matched / total, 2) if total else None,
        "valid_cases_are_representative": complete,
        "n_extracted": extracted,
        "n_extraction_failed": n_valid - extracted,
        "extraction_failed_pct": round(100.0 * (n_valid - extracted) / n_valid, 2) if n_valid else None,
        "n_boxed": boxed,
        "n_fallback_extraction": extracted - boxed,
        "n_reference_cases": len(refs),
        "missing_case_ids": missing_refs,
        "request_error_breakdown": error_breakdown,
        "judge_vs_det": {
            "n_valid": n_valid,
            "both_pass": both,
            "det_pass_judge_fail": det_only,
            "det_fail_judge_pass": judge_only,
            "both_fail": neither,
            "judge_pass": judge_pass,
        },
        "valid_case_ids": [r["test_case_id"] for r in valid],
        "mismatches": [r for r in valid if not r["exact_match"]],
        "cases": rows,
    }


# --------------------------------------------------------------------------
# Self-test
# --------------------------------------------------------------------------

SYNTHETIC_CASES = [
    # (reference, model_output, should_match)
    ("42", "The answer is \\boxed{42}.", True),
    ("42", "blah\nfinal: \\boxed{ 42 }", True),
    ("5", "#### 5", True),
    ("5", "So the answer is 5.", True),
    ("\\left( 3, \\frac{\\pi}{2} \\right)",
     "\\boxed{\\left( 3, \\frac{\\pi}{2} \\right)}", True),
    ("\\left( 3, \\frac{\\pi}{2} \\right)",
     "\\boxed{(3, \\pi/2)}", True),
    ("\\frac{1}{2}", "\\boxed{\\dfrac{1}{2}}", True),
    ("\\frac{1}{2}", "\\boxed{1/2}", True),
    ("\\frac{1}{2}", "\\boxed{0.5}", True),
    ("\\frac{3}{4}", "\\boxed{\\frac12}", False),
    ("2220", "\\boxed{2{,}220}", True),
    ("2220", "\\boxed{2,220}", True),
    ("1000", "\\boxed{1,000}", True),
    ("\\sqrt{2}", "\\boxed{\\sqrt2}", True),
    ("2\\sqrt{3}", "\\boxed{2 \\sqrt{3}}", True),
    ("\\sqrt{\\frac{3}{2}}", "\\boxed{\\sqrt{1.5}}", True),
    ("\\pi", "\\boxed{\\pi}", True),
    ("\\frac{\\pi}{4}", "\\boxed{0.7853981633974483}", True),
    ("3\\pi", "\\boxed{3\\pi}", True),
    ("p - q", "\\boxed{p-q}", True),
    ("x = 5", "\\boxed{5}", True),
    ("5", "\\boxed{x = 5}", True),
    ("\\text{none}", "\\boxed{\\text{none}}", True),
    ("36", "\\boxed{36^{\\circ}}", True),
    ("\\frac{9}{4}", "\\boxed{2.25}", True),
    ("\\frac{9}{4}", "\\boxed{\\frac{8}{4}}", False),
    ("15", "no boxed final answer here, sorry", False),
    ("0.75", "\\boxed{75\\%}", False),
    ("1,000", "\\boxed{1000}", True),
    ("\\begin{pmatrix} 1 \\\\ 2 \\end{pmatrix}", "\\boxed{\\begin{pmatrix}1\\\\2\\end{pmatrix}}", True),
    # units (both sides), ordinal suffix, mixed numbers, set ordering, symbolic algebra
    ("36", "\\boxed{36\\text{ miles}}", True),
    ("78", "\\boxed{78\\text{ dollars}}", True),
    ("\\frac{16}{27}", "\\boxed{\\frac{16}{27}\\text{ gallons}}", True),
    ("5.4 \\text{ cents}", "\\boxed{5.4}", True),
    ("12", "\\boxed{12^{\\text{th}}\\text{ grade}}", True),
    ("1,-2", "\\boxed{-2,1}", True),
    ("\\frac{639}{40}", "\\boxed{15\\frac{39}{40}\\text{ inches}}", True),
    ("6r^2-4r-24", "\\boxed{6r^2+(-4)r+(-24)}", True),
    ("11 \\sqrt{5} + 11", "\\boxed{11(1+\\sqrt5)}", True),
    ("(3,4]", "\\boxed{(3,4]}", True),
    ("(3,4]", "\\boxed{\\lambda\\in(3,4]}", True),
    ("160", "\\boxed{160\\text{ m}}", True),
    ("4", "\\boxed{4\\ \\text{inches per second}}", True),
]


def run_self_test(verbose: bool = True) -> int:
    failures = 0
    for i, (ref, out, should) in enumerate(SYNTHETIC_CASES):
        pred, method = extract_answer(out)
        got = answers_equal(ref, pred) if pred else False
        ok = got == should
        if not ok:
            failures += 1
        if verbose or not ok:
            status = "OK  " if ok else "FAIL"
            print(
                f"[{status}] #{i:02d} ref={ref!r} out={out!r} -> pred={pred!r} "
                f"({method}) got={got} want={should}"
            )
    print(f"\nself-test: {len(SYNTHETIC_CASES) - failures}/{len(SYNTHETIC_CASES)} passed")
    return 0 if failures == 0 else 1


# --------------------------------------------------------------------------
# Reporting
# --------------------------------------------------------------------------

def write_report(summary: dict, results_path: str, out_json: str, out_md: str) -> None:
    os.makedirs(os.path.dirname(out_json) or ".", exist_ok=True)
    payload = {
        "metric": "deterministic exact match (judge-independent)",
        "source_results_json": results_path,
        "run_complete": summary["run_complete"],
        "n_total": summary["n_total"],
        "n_valid": summary["n_valid"],
        "n_request_errors": summary["n_request_errors"],
        "n_matched": summary["n_matched"],
        "exact_match_pct": summary["exact_match_pct"],
        "exact_match_pct_of_all_cases": summary["exact_match_pct_of_all_cases"],
        "valid_cases_are_representative": summary["valid_cases_are_representative"],
        "n_extracted": summary["n_extracted"],
        "n_extraction_failed": summary["n_extraction_failed"],
        "extraction_failed_pct": summary["extraction_failed_pct"],
        "n_boxed": summary["n_boxed"],
        "n_fallback_extraction": summary["n_fallback_extraction"],
        "request_error_breakdown": summary["request_error_breakdown"],
        "judge_vs_det": summary["judge_vs_det"],
        "valid_case_ids": summary["valid_case_ids"],
        "missing_case_ids": summary["missing_case_ids"],
        "cases": summary["cases"],
    }
    with open(out_json, "w", encoding="utf-8") as f:
        json.dump(payload, f, ensure_ascii=False, indent=1)

    lines = ["# MATH-500 deterministic exact-match cross-check (judge-independent)", ""]
    if not summary["run_complete"]:
        lines += [
            "> ⚠️ **INCOMPLETE RUN — DO NOT CITE THIS AS A MATH-500 ACCURACY.**",
            f"> {summary['n_request_errors']}/{summary['n_total']} MATH-500 cases have no model output",
            "> because the API key hit its hard quota limit (HTTP 401/403). Request errors are",
            "> excluded from the accuracy denominator and tracked separately; but the surviving",
            "> subset is **not a random sample**, so even the valid-subset accuracy has no",
            "> statistical value for the model's true MATH-500 score.",
            "",
        ]
    lines += [
        f"- Source results JSON: `{results_path}`",
        f"- Cases in results: **{summary['n_total']}**; valid model outputs: **{summary['n_valid']}**; "
        f"request/quota errors: **{summary['n_request_errors']}**",
        f"- Deterministic exact match (valid cases only): **{summary['n_matched']}/{summary['n_valid']} = "
        f"{summary['exact_match_pct']:.2f}%**" if summary["n_valid"] else "- no valid cases",
        f"- For the record, matched/all-results: {summary['n_matched']}/{summary['n_total']} = "
        f"{summary['exact_match_pct_of_all_cases']:.2f}% (contaminated by request errors; not a score)",
        f"- Extracted an answer: {summary['n_extracted']}/{summary['n_valid']} valid cases "
        f"(extraction failures among valid: {summary['n_extraction_failed']})",
        f"- From `\\boxed{{}}`: {summary['n_boxed']}; fallback extraction: "
        f"{summary['n_fallback_extraction']}",
        "",
        "> Method: last `\\boxed{...}` in `model_output` (falls back to "
        "`reasoning_content`, then `####`/answer-phrase/last-line); LaTeX and numeric "
        "normalization; numeric equality within 1e-6. Reference answers from "
        "`datasets/foundation/math_math500.jsonl` (HuggingFaceH4/MATH-500).",
        "",
    ]
    if summary["n_request_errors"]:
        lines += ["## Request-error breakdown (not model answers)", ""]
        for err, cnt in summary["request_error_breakdown"].items():
            lines.append(f"- {cnt}x `{err}`")
        lines.append("")
    jv = summary["judge_vs_det"]
    lines += [
        "## Judge vs deterministic (valid cases only)",
        "",
        f"- valid cases: {jv['n_valid']}; judge pass: {jv['judge_pass']}; deterministic pass: "
        f"{summary['n_matched']}",
        f"- both pass: {jv['both_pass']}; det-pass/judge-fail: {jv['det_pass_judge_fail']}; "
        f"det-fail/judge-pass: {jv['det_fail_judge_pass']}; both fail: {jv['both_fail']}",
        "",
        "## Valid case ids (what actually got a model answer)",
        "",
        ", ".join(f"`{c}`" for c in summary["valid_case_ids"]) or "(none)",
        "",
        "## Mismatches (valid cases only)",
        "",
    ]
    if summary["mismatches"]:
        lines.append("| case | ref | extracted | method | harness judge passed |")
        lines.append("|---|---|---|---|---|")
        for r in summary["mismatches"]:
            ref_md = r["reference_answer"].replace("|", "\\|")
            pred_md = (r["extracted_answer"] or "—").replace("|", "\\|").replace("\n", " ")
            lines.append(
                f"| {r['test_case_id']} | `{ref_md}` | `{pred_md}` | "
                f"{r['extraction_method']} | {r['harness_passed']} |"
            )
    else:
        lines.append("(none)")
    lines += ["", "## Extraction failures", ""]
    fails = [r for r in summary["cases"] if (not r["extracted_answer"]) and not r.get("request_error")]
    if fails:
        for r in fails:
            lines.append(
                f"- `{r['test_case_id']}` ref=`{r['reference_answer']}`; output tail: "
                f"{r['model_output_tail'][-200:]!r}"
            )
    else:
        lines.append("(none)")
    with open(out_md, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


def main(argv: Optional[list[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--results", default="", help="full-run results JSON (glob ok)")
    ap.add_argument("--dataset", default="datasets/foundation/math_math500.jsonl")
    ap.add_argument("--source-dataset", default="HuggingFaceH4/MATH-500")
    ap.add_argument("--model-id", default=None, help="model_id entry inside results JSON")
    ap.add_argument("--out-json", default="results/kimi-k3-verify/math500_exact_match.json")
    ap.add_argument("--out-md", default="results/kimi-k3-verify/math500_exact_match.md")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--quiet-self-test", action="store_true")
    args = ap.parse_args(argv)

    if args.self_test:
        return run_self_test(verbose=not args.quiet_self_test)

    results_path = pick_results_file(args.results)
    refs = load_reference_answers(args.dataset, args.source_dataset)
    model_id, cases = load_model_cases(results_path, args.model_id)
    summary = score_cases(cases, refs)
    summary["model_id"] = model_id
    write_report(summary, results_path, args.out_json, args.out_md)

    print(f"results: {results_path} (model_id={model_id})")
    print(
        f"cases in results: {summary['n_total']} / reference answers: {summary['n_reference_cases']} "
        f"| valid model outputs: {summary['n_valid']} | request/quota errors: {summary['n_request_errors']}"
    )
    if not summary["run_complete"]:
        print("!! INCOMPLETE RUN: request errors are excluded from the accuracy denominator, "
              "but the surviving subset is not random -> do NOT cite as a MATH-500 score")
    print(
        f"deterministic exact match (valid cases only): {summary['n_matched']}/{summary['n_valid']} = "
        f"{summary['exact_match_pct']:.2f}%"
    )
    print(
        f"for the record matched/all cases: {summary['n_matched']}/{summary['n_total']} = "
        f"{summary['exact_match_pct_of_all_cases']:.2f}% (contaminated, not a score)"
    )
    print(
        f"extracted among valid: {summary['n_extracted']} (boxed {summary['n_boxed']}, "
        f"fallback {summary['n_fallback_extraction']}, extraction failures "
        f"{summary['n_extraction_failed']})"
    )
    jv = summary["judge_vs_det"]
    print(
        f"judge vs det (valid): both {jv['both_pass']}, det-only {jv['det_pass_judge_fail']}, "
        f"judge-only {jv['det_fail_judge_pass']}, neither {jv['both_fail']}"
    )
    print(f"wrote {args.out_json} and {args.out_md}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
