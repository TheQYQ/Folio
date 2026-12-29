#!/usr/bin/env python3
"""Maintainability Index (MI) collector for the SodaMD Rust workspace.

Only the Python standard library is used. The analyzer lexes Rust source
(comments and literals are not mistaken for code), drops test-only regions
(`#[cfg(test)]` items, `#[test]` functions and test-only files), then computes
per-function, per-file and per-module metrics.

Metric definitions (documented in MI_REPORT.md):

* SLOC: physical source lines containing at least one code token.
* Cyclomatic complexity (CC): 1 + decisions, where a decision is `if`, `for`,
  `while`, `loop`, a `match` arm (`=>`), `&&` or `||`. `?` is not counted.
* Halstead: token-based. Operators are punctuation and Rust keyword tokens;
  operands are identifiers, lifetimes and literals. Volume = N * log2(n).
* MI: normalized 0-100, the Visual Studio / radon formula without the comment
  bonus:
      MI = clamp((171 - 5.2*ln(V) - 0.23*CC - 16.2*ln(SLOC)) * 100 / 171, 0, 100)
* Function MI: the normalized formula above over the function's SLOC, CC and
  Volume (child functions excluded from the parent's counts).
* File MI: SLOC-weighted average of its functions' MI (Visual Studio style).
  A function-less file falls back to the formula over its aggregate values.
* Module MI: LOC-weighted average of its files' MI (per the observation spec).
* Project MI: LOC-weighted average of module MI (per the observation spec).

Run `python .maintainability/collect_mi.py --dry-run` to inspect, or `--write`
to append `.maintainability/observations.jsonl` and rewrite MI_REPORT.md.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import json
import math
import re
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Set, Tuple

DEFAULTS = {
    "project_mi_threshold": 35.0,
    "red_mi_threshold": 10.0,
    "red_loc_ratio_threshold": 0.30,
    "trend_n": 3,
}

CORE_MODULES = [
    "app::editor",
    "app::shell",
    "app::commands",
    "app::tex",
    "app::export",
    "markdown",
    "document",
    "fs",
]

DEFAULT_CONFIG = {
    "project_mi_threshold": DEFAULTS["project_mi_threshold"],
    "red_mi_threshold": DEFAULTS["red_mi_threshold"],
    "red_loc_ratio_threshold": DEFAULTS["red_loc_ratio_threshold"],
    "trend_n": DEFAULTS["trend_n"],
    "core_modules": CORE_MODULES,
    "allow_auto_full_refactor": False,
}

# Rust keywords treated as Halstead operators. `self`, `Self`, `super`, `crate`,
# `true` and `false` are left as identifiers (operands).
KEYWORDS = {
    "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum",
    "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
    "move", "mut", "pub", "ref", "return", "static", "struct", "trait", "type",
    "unsafe", "use", "where", "while", "yield", "union", "try",
}

# Multi-character punctuation. `<<`/`>>` are deliberately split into single
# characters because generic nesting (`Vec<Vec<T>>`) would otherwise group them.
MULTI_PUNCT = [
    "..=", "...", "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||",
    "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "..",
]

DECISION_KEYWORDS = {"if", "for", "while", "loop"}
DECISION_PUNCT = {"&&", "||", "=>"}


@dataclass
class Token:
    kind: str  # ident | kw | num | str | char | punct | lifetime
    text: str
    line: int
    end_line: int


@dataclass
class FunctionMetrics:
    file: str
    name: str
    line: int
    end_line: int
    sloc: int
    cc: int
    volume: float
    n1: int
    n2: int
    h1: int
    h2: int
    mi: float


@dataclass
class FileMetrics:
    path: str
    module: str
    sloc: int
    cc: int
    volume: float
    n1: int
    n2: int
    h1: int
    h2: int
    mi: float
    aggregate_mi: float = 0.0
    functions: List[FunctionMetrics] = field(default_factory=list)


def _is_ident_start(ch: str) -> bool:
    return ch == "_" or ch.isalpha()


def _is_ident_continue(ch: str) -> bool:
    return ch == "_" or ch.isalnum()


def _raw_string_prefix(text: str, i: int) -> Optional[Tuple[int, int]]:
    """Return (hash_count, quote_index) if a raw string starts at i."""
    n = len(text)
    j = i
    if j < n and text[j] == "r":
        j += 1
    elif j + 1 < n and text[j] in ("b", "c") and text[j + 1] == "r":
        j += 2
    else:
        return None
    k = j
    while k < n and text[k] == "#":
        k += 1
    if k < n and text[k] == '"':
        return (k - j, k)
    return None


def lex_rust(text: str) -> List[Token]:
    tokens: List[Token] = []
    n = len(text)
    i = 0
    line = 1
    while i < n:
        ch = text[i]
        if ch == "\n":
            line += 1
            i += 1
            continue
        if ch.isspace():
            i += 1
            continue

        # Comments (line comments and nested block comments).
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    if text[i] == "\n":
                        line += 1
                    i += 1
            continue

        # Raw strings and raw identifiers.
        raw = _raw_string_prefix(text, i)
        if raw is not None:
            hashes, quote = raw
            start_line = line
            j = quote + 1
            closer = '"' + "#" * hashes
            end = text.find(closer, j)
            if end == -1:
                end = n
            else:
                end += len(closer)
            line += text.count("\n", i, end)
            tokens.append(Token("str", text[i:end], start_line, line))
            i = end
            continue
        if (
            ch == "r"
            and i + 2 < n
            and text[i + 1] == "#"
            and _is_ident_start(text[i + 2])
        ):
            j = i + 3
            while j < n and _is_ident_continue(text[j]):
                j += 1
            tokens.append(Token("ident", text[i:j], line, line))
            i = j
            continue

        # Byte / C strings with a normal quoted body.
        if ch in ("b", "c") and i + 1 < n and text[i + 1] == '"':
            start_line = line
            j = i + 2
            while j < n:
                if text[j] == "\\":
                    if j + 1 < n and text[j + 1] == "\n":
                        line += 1
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                if text[j] == "\n":
                    line += 1
                j += 1
            tokens.append(Token("str", text[i:j], start_line, line))
            i = j
            continue

        # Plain string literal.
        if ch == '"':
            start_line = line
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    if j + 1 < n and text[j + 1] == "\n":
                        line += 1
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                if text[j] == "\n":
                    line += 1
                j += 1
            tokens.append(Token("str", text[i:j], start_line, line))
            i = j
            continue

        # Char literal or lifetime.
        if ch == "'":
            if i + 1 < n and text[i + 1] == "\\":
                j = i + 2
                if j + 1 < n and text[j] == "u" and text[j + 1] == "{":
                    # Unicode escape: '\u{1F600}'.
                    k = j + 2
                    while k < n and text[k] != "}":
                        k += 1
                    j = min(k + 2, n)
                else:
                    j = min(j + 2, n)
                tokens.append(Token("char", text[i:j], line, line))
                i = j
                continue
            if i + 2 < n and text[i + 2] == "'":
                tokens.append(Token("char", text[i:i + 3], line, line))
                i += 3
                continue
            if i + 1 < n and _is_ident_start(text[i + 1]):
                j = i + 2
                while j < n and _is_ident_continue(text[j]):
                    j += 1
                tokens.append(Token("lifetime", text[i:j], line, line))
                i = j
                continue

        # Identifiers / keywords.
        if _is_ident_start(ch):
            j = i + 1
            while j < n and _is_ident_continue(text[j]):
                j += 1
            word = text[i:j]
            tokens.append(Token("kw" if word in KEYWORDS else "ident", word, line, line))
            i = j
            continue

        # Numeric literals.
        if ch.isdigit():
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            if (
                j + 1 < n
                and text[j] == "."
                and text[j + 1].isdigit()
            ):
                j += 1
                while j < n and (text[j].isalnum() or text[j] == "_"):
                    j += 1
            tokens.append(Token("num", text[i:j], line, line))
            i = j
            continue

        # Punctuation / operators.
        matched = None
        for op in MULTI_PUNCT:
            if text.startswith(op, i):
                matched = op
                break
        if matched is not None:
            tokens.append(Token("punct", matched, line, line))
            i += len(matched)
        else:
            tokens.append(Token("punct", ch, line, line))
            i += 1

    return tokens


def _attr_end(tokens: Sequence[Token], start: int) -> Optional[int]:
    """If an attribute begins at `start`, return the index of its closing `]`."""
    n = len(tokens)
    if start >= n or tokens[start].text != "#":
        return None
    j = start + 1
    if j < n and tokens[j].text == "!":
        j += 1
    if j >= n or tokens[j].text != "[":
        return None
    depth = 0
    k = j
    while k < n:
        t = tokens[k].text
        if t == "[":
            depth += 1
        elif t == "]":
            depth -= 1
            if depth == 0:
                return k
        k += 1
    return None


def _match_brace(tokens: Sequence[Token], start: int) -> int:
    depth = 0
    for k in range(start, len(tokens)):
        t = tokens[k].text
        if t == "{":
            depth += 1
        elif t == "}":
            depth -= 1
            if depth == 0:
                return k
    return len(tokens) - 1


def _item_end(tokens: Sequence[Token], after_attr: int) -> int:
    n = len(tokens)
    k = after_attr + 1
    # Adjacent attributes belong to the same item.
    while k < n and tokens[k].text == "#":
        end = _attr_end(tokens, k)
        if end is None:
            break
        k = end + 1
    paren = bracket = brace = 0
    while k < n:
        t = tokens[k].text
        if t == "(":
            paren += 1
        elif t == ")":
            paren = max(0, paren - 1)
        elif t == "[":
            bracket += 1
        elif t == "]":
            bracket = max(0, bracket - 1)
        elif t == "{":
            if paren == 0 and bracket == 0 and brace == 0:
                return _match_brace(tokens, k)
            brace += 1
        elif t == "}":
            brace = max(0, brace - 1)
        elif t == ";" and paren == 0 and bracket == 0 and brace == 0:
            return k
        k += 1
    return n - 1


def _is_test_attribute(attr_tokens: Sequence[Token]) -> bool:
    texts = [t.text for t in attr_tokens]
    # texts includes leading '#' and '[' .. ']'
    if len(texts) >= 3 and texts[1:4] == ["[", "cfg", "("]:
        return len(texts) >= 6 and texts[4] == "test" and texts[5] == ")"
    if len(texts) >= 4 and texts[1:4] == ["[", "test", "]"]:
        return True
    return False


def strip_test_regions(tokens: Sequence[Token]) -> List[Token]:
    """Remove `#[cfg(test)]`/`#[test]` items and return the remaining tokens."""
    n = len(tokens)
    excluded = [False] * n
    i = 0
    while i < n:
        if tokens[i].text == "#":
            end = _attr_end(tokens, i)
            if end is not None and _is_test_attribute(tokens[i:end + 1]):
                item_end = _item_end(tokens, end)
                for k in range(i, item_end + 1):
                    excluded[k] = True
                i = item_end + 1
                continue
        i += 1
    return [tok for tok, drop in zip(tokens, excluded) if not drop]


def _metrics(sloc: int, cc: int, volume: float) -> float:
    if sloc <= 0:
        return 100.0
    raw = 171.0 - 5.2 * math.log(max(volume, 1.0)) - 0.23 * cc - 16.2 * math.log(sloc)
    return max(0.0, min(100.0, raw * 100.0 / 171.0))


def _sloc(tokens: Sequence[Token]) -> int:
    lines: Set[int] = set()
    for tok in tokens:
        for ln in range(tok.line, tok.end_line + 1):
            lines.add(ln)
    return len(lines)


def _halstead(tokens: Sequence[Token]) -> Tuple[int, int, int, int, float]:
    ops: Counter = Counter()
    operands: Counter = Counter()
    for tok in tokens:
        if tok.kind in ("punct", "kw"):
            ops[tok.text] += 1
        else:
            operands[tok.text] += 1
    n1 = sum(ops.values())
    n2 = sum(operands.values())
    h1 = len(ops)
    h2 = len(operands)
    vocab = h1 + h2
    volume = (n1 + n2) * math.log2(vocab) if vocab > 1 else 0.0
    return n1, n2, h1, h2, volume


def _cc(tokens: Sequence[Token]) -> int:
    cc = 1
    for tok in tokens:
        if tok.kind == "kw" and tok.text in DECISION_KEYWORDS:
            cc += 1
        elif tok.kind == "punct" and tok.text in DECISION_PUNCT:
            cc += 1
    return cc


@dataclass
class FnSpan:
    start: int
    end: int
    name: str
    line: int
    end_line: int


def find_functions(tokens: Sequence[Token]) -> List[FnSpan]:
    n = len(tokens)
    spans: List[FnSpan] = []
    i = 0
    while i < n:
        tok = tokens[i]
        if (
            tok.kind == "kw"
            and tok.text == "fn"
            and i + 1 < n
            and tokens[i + 1].kind == "ident"
        ):
            name = tokens[i + 1].text
            paren = bracket = brace = 0
            body_start: Optional[int] = None
            j = i + 2
            while j < n:
                t = tokens[j].text
                if t == "(":
                    paren += 1
                elif t == ")":
                    paren = max(0, paren - 1)
                elif t == "[":
                    bracket += 1
                elif t == "]":
                    bracket = max(0, bracket - 1)
                elif t == "{":
                    if paren == 0 and bracket == 0 and brace == 0:
                        body_start = j
                        break
                    brace += 1
                elif t == "}":
                    brace = max(0, brace - 1)
                elif t == ";" and paren == 0 and bracket == 0 and brace == 0:
                    break
                j += 1
            if body_start is not None:
                end = _match_brace(tokens, body_start)
                spans.append(FnSpan(i, end, name, tok.line, tokens[end].line))
                i = end + 1
                continue
        i += 1
    return spans


def _tokens_excluding_children(
    tokens: Sequence[Token], span: FnSpan, children: Sequence[FnSpan]
) -> List[Token]:
    if not children:
        return list(tokens[span.start:span.end + 1])
    parts: List[Token] = []
    cur = span.start
    for child in sorted(children, key=lambda c: c.start):
        if child.start > cur:
            parts.extend(tokens[cur:child.start])
        cur = max(cur, child.end + 1)
    if cur <= span.end:
        parts.extend(tokens[cur:span.end + 1])
    return parts


def module_for(path: str) -> str:
    p = path.replace("\\", "/")
    if p.startswith("crates/app/"):
        if "/editor/" in p or p.endswith("/editor.rs"):
            return "app::editor"
        if "/tex/" in p:
            return "app::tex"
        if p.endswith("/commands.rs") or "/commands/" in p:
            return "app::commands"
        if p.endswith("/pdf_export.rs"):
            return "app::export"
        if p.endswith("/main.rs") or p.endswith("/tabs.rs") or p.endswith("/build.rs"):
            return "app::shell"
        if p.endswith("/chrome.rs"):
            return "app::platform"
        return "app::ui"
    for crate in ("document", "markdown", "fs", "config", "theme"):
        if p.startswith("crates/%s/" % crate):
            return crate
    return "other"


def _is_test_file(rel: str) -> bool:
    p = rel.replace("\\", "/")
    parts = p.split("/")
    if "tests" in parts:
        return True
    if p.endswith("_tests.rs") or p.endswith("_test.rs"):
        return True
    return False


def analyze_file(root: Path, path: Path) -> Tuple[Optional[FileMetrics], List[str]]:
    rel = path.relative_to(root).as_posix()
    text = path.read_text(encoding="utf-8")
    all_tokens = lex_rust(text)
    tokens = strip_test_regions(all_tokens)

    warnings: List[str] = []
    if tokens:
        opens = sum(1 for t in tokens if t.text == "{")
        closes = sum(1 for t in tokens if t.text == "}")
        if opens != closes:
            warnings.append("%s: unbalanced braces (%d vs %d)" % (rel, opens, closes))

    spans = find_functions(tokens)
    # Build direct-child relationships for nested functions.
    children: List[List[FnSpan]] = [[] for _ in spans]
    stack: List[int] = []
    for idx, span in enumerate(spans):
        while stack and span.start > spans[stack[-1]].end:
            stack.pop()
        if stack:
            children[stack[-1]].append(span)
        stack.append(idx)

    functions: List[FunctionMetrics] = []
    for idx, span in enumerate(spans):
        body_tokens = _tokens_excluding_children(tokens, span, children[idx])
        n1, n2, h1, h2, volume = _halstead(body_tokens)
        cc = _cc(body_tokens)
        sloc = _sloc(body_tokens)
        mi = _metrics(sloc, cc, volume)
        functions.append(
            FunctionMetrics(
                file=rel,
                name=span.name,
                line=span.line,
                end_line=span.end_line,
                sloc=sloc,
                cc=cc,
                volume=volume,
                n1=n1,
                n2=n2,
                h1=h1,
                h2=h2,
                mi=mi,
            )
        )

    n1, n2, h1, h2, volume = _halstead(tokens)
    cc = _cc(tokens)
    sloc = _sloc(tokens)
    aggregate_mi = _metrics(sloc, cc, volume)
    fn_sloc = sum(fn.sloc for fn in functions)
    if fn_sloc > 0:
        mi = sum(fn.mi * fn.sloc for fn in functions) / fn_sloc
    else:
        mi = aggregate_mi
    return (
        FileMetrics(
            path=rel,
            module=module_for(rel),
            sloc=sloc,
            cc=cc,
            volume=volume,
            n1=n1,
            n2=n2,
            h1=h1,
            h2=h2,
            mi=mi,
            functions=functions,
            aggregate_mi=aggregate_mi,
        ),
        warnings,
    )


def crate_dependency_graph(root: Path) -> Tuple[Dict[str, Set[str]], int]:
    graph: Dict[str, Set[str]] = {}
    crates_dir = root / "crates"
    for manifest in sorted(crates_dir.glob("*/Cargo.toml")):
        name = manifest.parent.name
        edges: Set[str] = set()
        for line in manifest.read_text(encoding="utf-8").splitlines():
            m = re.search(r"sodamd-([a-z0-9_-]+)\s*=\s*\{\s*path", line)
            if m:
                edges.add(m.group(1))
        graph[name] = edges
    # Count cycles with DFS (workspace is small).
    color: Dict[str, int] = {}
    cycles = 0

    def visit(node: str) -> None:
        nonlocal cycles
        color[node] = 1
        for nxt in graph.get(node, ()):  # noqa: B905
            if color.get(nxt, 0) == 1:
                cycles += 1
            elif color.get(nxt, 0) == 0 and nxt in graph:
                visit(nxt)
        color[node] = 2

    for node in graph:
        if color.get(node, 0) == 0:
            visit(node)
    return graph, cycles


def load_history(path: Path) -> List[dict]:
    history: List[dict] = []
    if not path.exists():
        return history
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            history.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return history


def _git(root: Path, *args: str) -> str:
    try:
        out = subprocess.check_output(
            ["git", *args], cwd=str(root), stderr=subprocess.DEVNULL
        )
        return out.decode("utf-8", "replace").strip()
    except Exception:
        return ""


def module_churn(git_root: Path, since: str = "30 days ago") -> Tuple[Dict[str, int], int]:
    """Count, per module, how many commits touched its files since `since`."""
    out = _git(
        git_root,
        "log",
        "--since=" + since,
        "--name-only",
        "--format=@@%H",
        "--",
        "crates",
    )
    counts: Dict[str, int] = {}
    total = 0
    current: List[str] = []

    def flush() -> None:
        nonlocal total
        if not current:
            return
        total += 1
        for mod in sorted({module_for(path) for path in current}):
            counts[mod] = counts.get(mod, 0) + 1

    for line in out.splitlines():
        if line.startswith("@@"):
            flush()
            current = []
        elif line.strip():
            current.append(line.strip())
    flush()
    return counts, total


def _round(value: float, digits: int = 2) -> float:
    return round(float(value), digits)


def _fmt(value: float, digits: int = 2) -> str:
    return ("%." + str(digits) + "f") % value


def _decision(
    project_mi: float,
    red_modules: Sequence[str],
    red_loc_ratio: float,
    trend: Sequence[float],
    cfg: dict,
    history: List[dict],
    cycle_count: int,
    coverage: Optional[float],
) -> Tuple[str, str, List[str]]:
    trend_n = int(cfg["trend_n"])
    declining = len(trend) >= trend_n and all(
        trend[i] < trend[i - 1] for i in range(1, len(trend))
    )
    core_red = [m for m in cfg["core_modules"] if m in red_modules]
    a1 = project_mi < cfg["project_mi_threshold"] and declining
    a2 = red_loc_ratio > cfg["red_loc_ratio_threshold"] and bool(core_red)
    a3 = False
    structural: List[str] = []
    if cycle_count > 0:
        structural.append("crate dependency cycles: %d" % cycle_count)
    if len(history) + 1 >= trend_n and core_red:
        recent = (history + [{"red_modules_detail": [{"module": m} for m in red_modules]}])[-trend_n:]
        long_red = []
        for module in core_red:
            if all(
                any(d.get("module") == module for d in (h.get("red_modules_detail") or []))
                for h in recent
            ):
                long_red.append(module)
        if long_red:
            a3 = True
            structural.append(
                "core modules red for %d consecutive observations: %s"
                % (trend_n, ", ".join(long_red))
            )

    reasons: List[str] = []
    reasons.append("project_mi=%.2f (threshold %.2f)" % (project_mi, cfg["project_mi_threshold"]))
    reasons.append("red_loc_ratio=%.2f%% (threshold %.2f%%)" % (
        red_loc_ratio * 100.0, cfg["red_loc_ratio_threshold"] * 100.0
    ))
    reasons.append("red modules: %s" % (", ".join(red_modules) if red_modules else "none"))
    reasons.append("trend points=%d (need %d consecutive declines)" % (len(trend), trend_n))
    if len(history) + 1 < trend_n:
        reasons.append("insufficient observation history; A1/A3 trend conditions not met")
    reasons.append("crate dependency cycles=%d" % cycle_count)
    if coverage is not None:
        reasons.append("line coverage=%.2f%%" % coverage)
    else:
        reasons.append("line coverage not provided")

    if a1 or a2 or a3:
        triggers = []
        if a1:
            triggers.append("A1 project MI below threshold with %d consecutive declines" % trend_n)
        if a2:
            triggers.append("A2 red module LOC ratio above threshold with core module(s) red: %s" % ", ".join(core_red))
        if a3:
            triggers.append("A3 structural evidence: " + "; ".join(structural))
        return "FULL_REFACTOR_PROPOSAL", "; ".join(reasons + triggers), triggers
    actions = [
        "Record baseline maintainability observation and keep history in .maintainability/observations.jsonl",
        "Adopt the documented module boundary map and interface contracts",
        "Work module-by-module using the prioritized task list; keep public API and GFM conformance baseline intact",
        "Re-run .maintainability/collect_mi.py after each commit and append a new observation",
    ]
    return "MODULARIZE_AND_DEVELOP", "; ".join(reasons), actions


def build_report(
    obs: dict,
    files: Sequence[FileMetrics],
    modules: Dict[str, dict],
    red_files: Sequence[FileMetrics],
    functions: Sequence[FunctionMetrics],
) -> str:
    lines: List[str] = []
    ts = obs["timestamp"]
    commit = obs["commit"]
    short = commit[:7] if commit else "unknown"
    cfg = obs["thresholds"]
    lines.append("# SodaMD Maintainability Index Report")
    lines.append("")
    lines.append("| Field | Value |")
    lines.append("|---|---|")
    lines.append("| Observed at | %s |" % ts)
    lines.append("| Commit | `%s` |" % commit)
    lines.append("| Tool | `%s` |" % obs["tool"])
    lines.append("| Language / stack | Rust 2024 workspace (6 crates, egui/eframe) |")
    lines.append("| Project MI (LOC-weighted) | **%s** |" % _fmt(obs["project_mi"]))
    lines.append("| Red modules (MI < %s) | %s |" % (_fmt(cfg["red_mi_threshold"], 1), obs["red_module_count"]))
    lines.append("| Red module LOC ratio | %s%% |" % _fmt(obs["red_loc_ratio"] * 100.0))
    lines.append("| Decision | **%s** |" % obs["decision"])
    lines.append("")
    lines.append("## 1. Scope and methodology")
    lines.append("")
    lines.append("- Analyzed files: %d Rust source files under `crates/` (production code)." % obs["file_count"])
    lines.append("- Excluded as test-only: `crates/*/tests/**` and `*_tests.rs` files; `#[cfg(test)]` items and `#[test]` functions are stripped from the token stream before metrics are computed.")
    lines.append("- SLOC = physical lines containing at least one non-comment code token.")
    lines.append("- Cyclomatic complexity (CC) = 1 + `if` + `for` + `while` + `loop` + `match` arms (`=>`) + `&&` + `||`. The `?` operator is not counted.")
    lines.append("- Halstead: token-based; operators are punctuation and Rust keyword tokens, operands are identifiers, lifetimes and literals. Volume `V = (N1 + N2) * log2(n1 + n2)`.")
    lines.append("- MI (normalized 0-100): `clamp((171 - 5.2*ln(V) - 0.23*CC - 16.2*ln(SLOC)) * 100 / 171, 0, 100)`.")
    lines.append("- File MI = SLOC-weighted average of its functions' MI; a function-less file falls back to the formula over its aggregate values. Module MI = SLOC-weighted average of file MI. Project MI = SLOC-weighted average of module MI.")
    lines.append("- Weights use production SLOC (test code excluded so tests do not mask production maintainability).")
    lines.append("")
    lines.append("Thresholds in force: project MI < %s, red module MI < %s, red module LOC ratio > %s%%, trend window %d observations." % (
        _fmt(cfg["project_mi_threshold"], 1),
        _fmt(cfg["red_mi_threshold"], 1),
        _fmt(cfg["red_loc_ratio_threshold"] * 100.0, 1),
        int(cfg["trend_n"]),
    ))
    lines.append("")
    lines.append("These are the suggested defaults from the task template; MI formulas that penalize file size and volume are sensitive to calibration. If these thresholds are intentional, no action is needed.")
    lines.append("")
    lines.append("## 2. Current MI overview")
    lines.append("")
    lines.append("| Module | Files | SLOC | Functions | Avg CC/fn | Module MI | Status |")
    lines.append("|---|---:|---:|---:|---:|---:|---|")
    for name in sorted(modules, key=lambda m: (modules[m]["red"], -modules[m]["loc"], m)):
        m = modules[name]
        avg_cc = (m["cc"] / m["function_count"]) if m["function_count"] else 0.0
        status = "RED" if m["red"] else "OK"
        lines.append("| `%s` | %d | %d | %d | %s | %s | %s |" % (
            name, m["file_count"], m["loc"], m["function_count"],
            _fmt(avg_cc), _fmt(m["mi"]), status,
        ))
    lines.append("| **Total / project** | %d | %d | %d | %s | **%s** | %s |" % (
        obs["file_count"], obs["sloc"], obs["function_count"],
        _fmt(obs["avg_function_cc"]), _fmt(obs["project_mi"]),
        "RED" if obs["project_mi"] < cfg["project_mi_threshold"] else "OK",
    ))
    lines.append("")
    lines.append("## 3. Red modules and red files")
    lines.append("")
    red_mods = [m for m in modules if modules[m]["red"]]
    if red_mods:
        lines.append("Red modules (module MI < %s):" % _fmt(cfg["red_mi_threshold"], 1))
        lines.append("")
        for name in sorted(red_mods):
            m = modules[name]
            lines.append("- `%s`: MI %s, SLOC %d (%.1f%% of project), %d files" % (
                name, _fmt(m["mi"]), m["loc"], m["loc"] * 100.0 / obs["sloc"] if obs["sloc"] else 0.0, m["file_count"]
            ))
    else:
        lines.append("No red modules (all module MI >= %s)." % _fmt(cfg["red_mi_threshold"], 1))
    lines.append("")
    if red_files:
        lines.append("Lowest-MI production files (top 10):")
        lines.append("")
        lines.append("| File | Module | SLOC | CC | Volume | MI |")
        lines.append("|---|---|---:|---:|---:|---:|")
        for f in red_files[:10]:
            lines.append("| `%s` | `%s` | %d | %d | %s | %s |" % (
                f.path, f.module, f.sloc, f.cc, _fmt(f.volume, 0), _fmt(f.mi)
            ))
        lines.append("")
    lines.append("Lowest-MI functions (top 10):")
    lines.append("")
    lines.append("| Function | File:line | SLOC | CC | Volume | MI |")
    lines.append("|---|---|---:|---:|---:|---:|")
    for fn in functions[:10]:
        lines.append("| `%s` | `%s:%d` | %d | %d | %s | %s |" % (
            fn.name, fn.file, fn.line, fn.sloc, fn.cc, _fmt(fn.volume, 0), _fmt(fn.mi)
        ))
    lines.append("")
    lines.append("## 4. Trend")
    lines.append("")
    lines.append("- Observation history: %d record(s) in `.maintainability/observations.jsonl` (this record included)." % obs["observation_count"])
    lines.append("- Recent project MI series (window %d): `%s`" % (int(cfg["trend_n"]), obs["trend"]))
    if obs["trend_declining"]:
        lines.append("- Trend: **declining for %d consecutive observations**." % int(cfg["trend_n"]))
    elif len(obs["trend"]) < int(cfg["trend_n"]):
        lines.append("- Trend: **insufficient history** (need %d consecutive observations; have %d)." % (int(cfg["trend_n"]), len(obs["trend"])))
    else:
        lines.append("- Trend: not a %d-point consecutive decline." % int(cfg["trend_n"]))
    lines.append("")
    lines.append("## 5. Decision basis and auxiliary evidence")
    lines.append("")
    lines.append("- Reason: %s" % obs["reason"])
    aux = obs["auxiliary"]
    lines.append("- Auxiliary evidence: crate dependency cycles = %d; line coverage = %s; git churn (last 30 days, commits touching Rust) = %s; open defect rate unavailable offline (no issue tracker access, not fabricated)." % (
        aux["crate_dependency_cycles"],
        ("%s%%" % _fmt(aux["line_coverage_percent"])) if aux.get("line_coverage_percent") is not None else "not measured",
        aux.get("rust_commits_30d", "n/a"),
    ))
    churn = aux.get("change_frequency_30d", {}).get("commits_by_module", {})
    if churn:
        lines.append("- 30-day commit frequency by module (commits touching the module): %s." % ", ".join(
            "`%s`=%d" % (m, n) for m, n in sorted(churn.items(), key=lambda kv: (-kv[1], kv[0]))
        ))
    lines.append("- Test-only code excluded from MI weights: yes; tests remain in the normal test/gate runs.")
    lines.append("")
    lines.append("## 6. This round's execution")
    lines.append("")
    for action in obs["actions"]:
        lines.append("- %s" % action)
    lines.append("")
    lines.append("## 7. Module boundary map (for modular development)")
    lines.append("")
    lines.append("| Module | Ownership | Primary files |")
    lines.append("|---|---|---|")
    lines.append("| `app::shell` | App lifecycle, window/event loop, tab model, workspace/session state | `crates/app/src/bin/sodamd/main.rs`, `tabs.rs`, `build.rs` |")
    lines.append("| `app::ui` | Menus, dialogs, widgets, design-token styling, embedded fonts, icons, i18n | `dialogs.rs`, `menus.rs`, `widgets.rs`, `style.rs`, `fonts.rs`, `icons.rs`, `crates/app/src/i18n.rs` |")
    lines.append("| `app::platform` | OS-specific window chrome and shell integration (only Win32 boundary) | `chrome.rs` |")
    lines.append("| `app::editor` | Markdown editing surface: spans, layout, view, table grid, decorations, undo bridge, images | `editor/**`, `editor.rs` |")
    lines.append("| `app::commands` | Text commands, table model, editing transformations | `commands.rs`, `commands/table_model.rs` |")
    lines.append("| `app::export` | PDF/HTML export pipeline and print integration | `pdf_export.rs` |")
    lines.append("| `app::tex` | TeX Live discovery, process runner, formula/document compile, cache and service | `tex/**` |")
    lines.append("| `document` | Block tree (GFM corpus only), outline extraction, disk version history | `crates/document/src/**` |")
    lines.append("| `markdown` | pulldown-cmark parse/serialize, HTML export, GFM conformance suite | `crates/markdown/src/**` |")
    lines.append("| `fs` | Encoding detection, atomic writes, watcher, tree ops, media import | `crates/fs/src/**` |")
    lines.append("| `config` | Preferences persistence | `crates/config/src/**` |")
    lines.append("| `theme` | Design tokens, theme presets, generated preset table | `crates/theme/src/**`, `crates/theme/build.rs` |")
    lines.append("")
    lines.append("Interface contracts (current, to preserve during modular work):")
    lines.append("")
    lines.append("- Dependencies stay one-directional: `app` -> `{config, document, fs, markdown, theme}` and `markdown` -> `document`; no crate cycles (verified: %d)." % aux["crate_dependency_cycles"])
    lines.append("- `Tab.text` remains the single runtime source of truth; every edit goes through `Tab::edited()` and the external-edit closure (`select_chars` -> `text_replaced` -> `feed_undo`).")
    lines.append("- `editor::markdown::spans` returns ordered, non-overlapping document-byte ranges covering the source; `editor::layout` preserves exact coverage.")
    lines.append("- Cross-module UI state stays in `Shell`; background work returns through typed results carrying generation counters.")
    lines.append("- Public API, GFM block-tree round-trip 672/672, GFM HTML export assertions 672/672, and all four gates must not regress.")
    lines.append("")
    lines.append("Migration order and prioritized development task list:")
    lines.append("")
    lines.append("1. `app::shell` / `app::editor` boundary: extract non-rendering helpers from `main.rs` and `editor/view.rs` into their owning modules before adding features; keep re-exports stable.")
    lines.append("2. `app::ui` / `app::platform`: keep Win32 `unsafe` isolated in `chrome.rs`; route platform actions through existing shell/chrome functions.")
    lines.append("3. `app::commands` / `app::editor`: preserve the char/byte offset conversion entry points and avoid duplicate conversions.")
    lines.append("4. `app::tex` / `app::export`: keep TeX services behind the existing service queue; exports must degrade gracefully when TeX Live is absent.")
    lines.append("5. `document`, `markdown`, `fs`, `config`, `theme`: hold public APIs and GFM baselines; change only behind existing entry points.")
    lines.append("")
    lines.append("## 8. Test and gate results")
    lines.append("")
    lines.append("See the final response/commit record for this round; run the four gates after any product change:")
    lines.append("")
    lines.append("```bash")
    lines.append("cargo fmt --all -- --check")
    lines.append("cargo clippy --workspace --all-targets -- -D warnings")
    lines.append("cargo test --workspace")
    lines.append("cargo build --workspace")
    lines.append("```")
    lines.append("")
    lines.append("## 9. Next steps")
    lines.append("")
    if obs["decision"] == "FULL_REFACTOR_PROPOSAL":
        lines.append("- A full-refactor proposal has been triggered. Per policy, stop code changes and wait for human approval before executing the staged plan.")
    else:
        lines.append("- Continue module-by-module development under `MODULARIZE_AND_DEVELOP`; each commit appends a fresh observation with `python .maintainability/collect_mi.py --write`.")
        lines.append("- Track project MI, red module LOC ratio and trend; if A1/A2/A3 trigger, revert to a `FULL_REFACTOR_PROPOSAL` with impact and rollback plan.")
    lines.append("")
    return "\n".join(lines)


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root (default: current directory)")
    parser.add_argument(
        "--git-root",
        default=None,
        help="git repository root for commit/churn metadata (default: --root)",
    )
    parser.add_argument(
        "--commit",
        default=None,
        help="override the recorded commit id (for analyzing an exported snapshot)",
    )
    parser.add_argument(
        "--output-dir",
        default=None,
        help="directory for observations.jsonl and MI_REPORT.md (default: <root>/.maintainability)",
    )
    parser.add_argument("--branch-label", default=None, help="override the recorded branch name")
    parser.add_argument("--config", help="JSON threshold config (optional)")
    parser.add_argument("--dry-run", action="store_true", help="print JSON without writing files")
    parser.add_argument("--write", action="store_true", help="append observation and update MI_REPORT.md")
    parser.add_argument("--line-coverage", type=float, default=None, help="optional measured line coverage percent")
    args = parser.parse_args(argv)

    if not args.dry_run and not args.write:
        parser.error("choose --dry-run or --write")

    root = Path(args.root).resolve()
    git_root = Path(args.git_root).resolve() if args.git_root else root
    obs_dir = Path(args.output_dir).resolve() if args.output_dir else root / ".maintainability"
    obs_path = obs_dir / "observations.jsonl"
    report_path = obs_dir / "MI_REPORT.md"

    cfg = dict(DEFAULT_CONFIG)
    if args.config:
        cfg.update(json.loads(Path(args.config).read_text(encoding="utf-8")))

    files: List[FileMetrics] = []
    warnings: List[str] = []
    for path in sorted((root / "crates").rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        if _is_test_file(rel):
            continue
        fm, warn = analyze_file(root, path)
        warnings.extend(warn)
        if fm is not None:
            files.append(fm)

    files_by_mod: Dict[str, List[FileMetrics]] = {}
    all_functions: List[FunctionMetrics] = []
    for f in files:
        files_by_mod.setdefault(f.module, []).append(f)
        all_functions.extend(f.functions)

    total_sloc = sum(f.sloc for f in files)
    modules: Dict[str, dict] = {}
    for name, mfiles in files_by_mod.items():
        loc = sum(f.sloc for f in mfiles)
        weighted = sum(f.mi * f.sloc for f in mfiles) / loc if loc else 100.0
        fns = [fn for f in mfiles for fn in f.functions]
        modules[name] = {
            "loc": loc,
            "sloc": loc,
            "mi": weighted,
            "red": weighted < cfg["red_mi_threshold"],
            "file_count": len(mfiles),
            "function_count": len(fns),
            "cc": sum(f.cc for f in mfiles),
            "volume": sum(f.volume for f in mfiles),
            "mi_source": "LOC-weighted average of file MI",
        }
    project_mi = (
        sum(m["mi"] * m["loc"] for m in modules.values()) / total_sloc
        if total_sloc
        else 100.0
    )
    red_modules = sorted(m for m, d in modules.items() if d["red"])
    red_loc = sum(modules[m]["loc"] for m in red_modules)
    red_loc_ratio = red_loc / total_sloc if total_sloc else 0.0
    red_module_ratio = len(red_modules) / len(modules) if modules else 0.0
    core_red = [m for m in cfg["core_modules"] if m in red_modules]

    graph, cycle_count = crate_dependency_graph(root)
    history = load_history(obs_path)
    historical_mi = [round(float(h.get("project_mi", 0.0)), 2) for h in history if isinstance(h, dict)]
    series = historical_mi + [_round(project_mi)]
    trend = series[-int(cfg["trend_n"]):]

    churn_by_module, rust_commits = module_churn(git_root)

    decision, reason, actions = _decision(
        project_mi, red_modules, red_loc_ratio, trend, cfg, history, cycle_count, args.line_coverage
    )

    commit = args.commit or _git(git_root, "rev-parse", "HEAD")
    branch = args.branch_label or _git(git_root, "rev-parse", "--abbrev-ref", "HEAD")
    timestamp = _dt.datetime.now().astimezone().isoformat(timespec="seconds")

    all_functions_sorted = sorted(all_functions, key=lambda fn: (fn.mi, -fn.cc))
    lowest_funcs = [
        {
            "file": fn.file, "line": fn.line, "name": fn.name, "sloc": fn.sloc,
            "cc": fn.cc, "volume": round(fn.volume, 1), "mi": _round(fn.mi),
        }
        for fn in all_functions_sorted[:15]
    ]
    lowest_files = [
        {
            "path": f.path, "module": f.module, "sloc": f.sloc, "cc": f.cc,
            "volume": round(f.volume, 1), "mi": _round(f.mi),
        }
        for f in sorted(files, key=lambda f: (f.mi, -f.sloc))[:15]
    ]

    avg_function_cc = (
        sum(fn.cc for fn in all_functions) / len(all_functions) if all_functions else 0.0
    )
    avg_function_mi = (
        sum(fn.mi for fn in all_functions) / len(all_functions) if all_functions else 0.0
    )

    record = {
        "timestamp": timestamp,
        "commit": commit,
        "branch": branch,
        "project_mi": _round(project_mi),
        "red_module_ratio": _round(red_module_ratio, 4),
        "red_loc_ratio": _round(red_loc_ratio, 4),
        "trend": [_round(v) for v in trend],
        "decision": decision,
        "reason": reason,
        "actions": actions,
        "thresholds": cfg,
        "tool": "custom Python stdlib Rust token analyzer (.maintainability/collect_mi.py)",
        "metric_scope": {
            "files": len(files),
            "sloc": total_sloc,
            "functions": len(all_functions),
            "test_code_excluded": True,
            "mi_formula": "clamp((171 - 5.2*ln(V) - 0.23*CC - 16.2*ln(SLOC))*100/171, 0, 100)",
        },
        "modules": {
            name: {k: (_round(v) if isinstance(v, float) else v) for k, v in m.items()}
            for name, m in sorted(modules.items())
        },
        "red_modules": red_modules,
        "red_modules_detail": [{"module": m, "mi": _round(modules[m]["mi"]), "loc": modules[m]["loc"]} for m in red_modules],
        "red_module_count": len(red_modules),
        "sloc": total_sloc,
        "file_count": len(files),
        "function_count": len(all_functions),
        "avg_function_cc": _round(avg_function_cc),
        "avg_function_mi": _round(avg_function_mi),
        "trend_declining": (
            len(trend) >= int(cfg["trend_n"])
            and all(trend[i] < trend[i - 1] for i in range(1, len(trend)))
        ),
        "observation_count": len(history) + 1,
        "lowest_files": lowest_files,
        "lowest_functions": lowest_funcs,
        "auxiliary": {
            "crate_dependency_graph": {k: sorted(v) for k, v in graph.items()},
            "crate_dependency_cycles": cycle_count,
            "line_coverage_percent": args.line_coverage,
            "rust_commits_30d": rust_commits,
            "change_frequency_30d": {
                "window": "30 days",
                "commits_by_module": {k: churn_by_module[k] for k in sorted(churn_by_module)},
            },
            "lexer_warnings": warnings,
            "missing": [] if args.line_coverage is not None else ["line_coverage_percent (run cargo llvm-cov and pass --line-coverage)"],
        },
    }

    report = build_report(record, files, modules, sorted(files, key=lambda f: (f.mi, -f.sloc)), all_functions_sorted)

    if args.dry_run:
        print(json.dumps(record, indent=2, ensure_ascii=False))
        if warnings:
            print("WARNINGS: %s" % warnings, file=sys.stderr)
        return 0

    obs_dir.mkdir(exist_ok=True)
    with obs_path.open("a", encoding="utf-8", newline="\n") as fh:
        fh.write(json.dumps(record, ensure_ascii=False) + "\n")
    with report_path.open("w", encoding="utf-8", newline="\n") as fh:
        fh.write(report)
    def _display(p: Path) -> str:
        try:
            return str(p.relative_to(root))
        except ValueError:
            return str(p)

    print("Appended observation to %s" % _display(obs_path))
    print("Wrote %s" % _display(report_path))
    print("project_mi=%.2f red_loc_ratio=%.2f%% decision=%s" % (
        record["project_mi"], record["red_loc_ratio"] * 100.0, record["decision"]
    ))
    if warnings:
        print("WARNINGS:", warnings, file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
