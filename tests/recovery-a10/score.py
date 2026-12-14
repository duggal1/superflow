#!/usr/bin/env python3
"""a10 scorer: WER vs Willow reference text. Private local only (reads manifests/rows under a10).

Usage:
  python3 -I score.py --selftest
  python3 -I score.py <rows.jsonl> --manifest <manifest.json> [--arm pipe:auto] [--field final|raw|clean] [--out per_clip.json]

Normalization (shared ref/hyp): lowercase, punctuation stripped (decimals kept),
fillers removed, English number words -> digits (incl. lakh/crore). Same family as
quality-20261212/scripts/score.py; edit counts come from a DP backtrace here.
Metrics per clip: edits split into insertions/deletions/substitutions.
Aggregates: micro WER (total edits/total ref words), macro WER (mean per-clip,
ref>0 clips), empty rate (hyp norm empty / scored clips), exact first/last word
(denominator ref>0), script flips (hyp Devanagari-majority, ref Latin), number
retention (multiset digit-token intersection / ref digit tokens), negation
(retention = clips with ref negation whose hyp negation count equals ref count).
For --field final, rows whose status is not ok/no_speech count as empty output
(production inserts nothing) and as failed; raw field ignores status.
Prints aggregates only. Per-clip detail (incl. no transcript text) to --out.
"""
import argparse, collections, json, re, statistics, sys

FILLERS = {"um", "uh", "erm", "er", "hmm", "ah", "mm", "uhh", "umm", "hm"}
UNITS = {w: i for i, w in enumerate("zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split())}
TENS = {w: 20 + 10 * i for i, w in enumerate("twenty thirty forty fifty sixty seventy eighty ninety".split())}
SCALES = {"hundred": 100, "thousand": 1000, "million": 10**6, "billion": 10**9, "lakh": 10**5, "crore": 10**7}
NEG = re.compile(r"\b(?:no|not|never|cannot|without|neither|nor|nothing|nobody|none)\b|n['’]t\b", re.I)

def deva(s): return sum(1 for ch in s or "" if "ऀ" <= ch <= "ॿ")
def latin(s): return sum(1 for ch in s or "" if ch.isascii() and ch.isalpha())

def numberize(tokens):
    out, i = [], 0
    while i < len(tokens):
        if tokens[i] in UNITS or tokens[i] in TENS:
            total, cur, j = 0, 0, i
            while j < len(tokens):
                t = tokens[j]
                if t in TENS or (t in UNITS and UNITS[t] >= 10):
                    if 10 <= cur < 100 and not total: break
                if t in UNITS:
                    if cur % 10 or (cur and cur < 20): break
                    cur += UNITS[t]
                elif t in TENS: cur += TENS[t]
                elif t == "hundred" and cur: cur *= 100
                elif t in SCALES and t != "hundred" and (cur or total):
                    total += max(cur, 1) * SCALES[t]; cur = 0
                elif t == "and" and j + 1 < len(tokens) and (tokens[j + 1] in UNITS or tokens[j + 1] in TENS) and (cur >= 100 or total):
                    pass
                else: break
                j += 1
            val = str(total + cur)
            if j + 1 < len(tokens) and tokens[j] == "point" and tokens[j + 1] in UNITS and UNITS[tokens[j + 1]] < 10:
                digits = ""; j += 1
                while j < len(tokens) and tokens[j] in UNITS and UNITS[tokens[j]] < 10:
                    digits += str(UNITS[tokens[j]]); j += 1
                val += "." + digits
            out.append(val); i = j
        else:
            out.append(tokens[i]); i += 1
    return out

def norm(s):
    s = (s or "").lower().replace("’", "'").replace("%", " percent ").replace("&", " and ")
    s = re.sub(r"(?<=\d),(?=\d{3})", "", s)
    s = re.sub(r"[\-–—/_]", " ", s)
    s = re.sub(r"[^\w'\s.]|(?<!\d)\.|\.(?!\d)", " ", s)
    toks = [t.strip("'") for t in s.split()]
    toks = [t for t in toks if t and t not in FILLERS]
    return numberize(toks)

def edit_counts(ref, hyp):
    """DP + backtrace -> (ins, del, sub). del = ref word missing in hyp."""
    n, m = len(ref), len(hyp)
    D = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(1, n + 1): D[i][0] = i
    for j in range(1, m + 1): D[0][j] = j
    for i in range(1, n + 1):
        for j in range(1, m + 1):
            D[i][j] = min(D[i - 1][j] + 1, D[i][j - 1] + 1, D[i - 1][j - 1] + (ref[i - 1] != hyp[j - 1]))
    ins = dele = sub = 0; i, j = n, m
    while i > 0 or j > 0:
        if i > 0 and j > 0 and D[i][j] == D[i - 1][j - 1] + (ref[i - 1] != hyp[j - 1]):
            if ref[i - 1] != hyp[j - 1]: sub += 1
            i -= 1; j -= 1
        elif j > 0 and D[i][j] == D[i][j - 1] + 1:
            ins += 1; j -= 1
        else:
            dele += 1; i -= 1
    return ins, dele, sub

def clip_metrics(ref_text, hyp_text, status, field):
    failed = field == "final" and status not in ("ok", "no_speech", None)
    hyp_eff = "" if failed else (hyp_text or "")
    R, H = norm(ref_text), norm(hyp_eff)
    ins, dele, sub = edit_counts(R, H)
    rn = collections.Counter(t for t in R if re.fullmatch(r"\d+(?:\.\d+)?", t))
    hn = collections.Counter(t for t in H if re.fullmatch(r"\d+(?:\.\d+)?", t))
    nref = len(NEG.findall(ref_text or "")); nhyp = len(NEG.findall(hyp_eff))
    return {"ref_words": len(R), "hyp_words": len(H), "ins": ins, "del": dele, "sub": sub,
            "edits": ins + dele + sub, "empty": len(H) == 0, "failed": bool(failed),
            "script_flip": deva(hyp_eff) > latin(hyp_eff) and deva(hyp_eff) > 0 and latin(ref_text) > 0,
            "first_ok": bool(R and H and R[0] == H[0]), "last_ok": bool(R and H and R[-1] == H[-1]),
            "num_ref": sum(rn.values()), "num_kept": sum((rn & hn).values()),
            "neg_ref": nref, "neg_hyp": nhyp, "neg_equal": nref > 0 and nref == nhyp}

def summarize(ms, label):
    n = len(ms); W = sum(m["ref_words"] for m in ms); E = sum(m["edits"] for m in ms)
    wr = [m["edits"] / m["ref_words"] for m in ms if m["ref_words"] > 0]
    has_neg = [m for m in ms if m["neg_ref"] > 0]
    def frac(num, den): return f"{num}/{den}"
    return {"set": label, "n_clips": n, "ref_words": W,
            "micro_wer": round(E / W, 4) if W else None,
            "macro_wer": round(statistics.mean(wr), 4) if wr else None,
            "median_clip_wer": round(statistics.median(wr), 4) if wr else None,
            "ins": sum(m["ins"] for m in ms), "del": sum(m["del"] for m in ms), "sub": sum(m["sub"] for m in ms),
            "empty": frac(sum(m["empty"] for m in ms), n), "failed": frac(sum(m["failed"] for m in ms), n),
            "first_word": frac(sum(m["first_ok"] for m in ms), len(wr)),
            "last_word": frac(sum(m["last_ok"] for m in ms), len(wr)),
            "script_flips": frac(sum(m["script_flip"] for m in ms), n),
            "numbers_kept": frac(sum(m["num_kept"] for m in ms), sum(m["num_ref"] for m in ms)),
            "negation_equal": frac(sum(m["neg_equal"] for m in has_neg), len(has_neg)),
            "neg_tokens_ref/hyp": f"{sum(m['neg_ref'] for m in ms)}/{sum(m['neg_hyp'] for m in ms)}"}

def selftest():
    cases = [
        # (ref, hyp, expect (ins,del,sub), note)
        ("the cat sat", "the dog sat down", (1, 0, 1), "sub+ins"),
        ("the cat sat", "", (0, 3, 0), "empty hyp = all deletions"),
        ("twenty five dollars and do not go", "25 dollars and do not go", (0, 0, 0), "number words normalize"),
        ("hello world", "hello", (0, 1, 0), "missing last word"),
    ]
    ok = True
    for ref, hyp, exp, note in cases:
        got = edit_counts(norm(ref), norm(hyp))
        good = got == exp
        print(f"selftest {note}: ref={ref!r} hyp={hyp!r} got={got} expect={exp} {'OK' if good else 'FAIL'}")
        ok &= good
    m = clip_metrics("do not deploy this", "deploy this", "ok", "final")
    good = m["neg_equal"] is False and m["last_ok"] is True
    print(f"selftest negation-drop detected: {m} {'OK' if good else 'FAIL'}"); ok &= good
    m2 = clip_metrics("hello world today", "नमस्ते दुनिया आज", "ok", "final")
    good = m2["script_flip"] is True
    print(f"selftest script-flip detected: flip={m2['script_flip']} {'OK' if good else 'FAIL'}"); ok &= good
    m3 = clip_metrics("hello world", "", "cleanup_error", "final")
    good = m3["failed"] is True and m3["empty"] is True and m3["edits"] == 2
    print(f"selftest failed-status counts empty: {m3} {'OK' if good else 'FAIL'}"); ok &= good
    print("SELFTEST", "PASS" if ok else "FAIL")
    return 0 if ok else 1

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("rows", nargs="?")
    ap.add_argument("--manifest"); ap.add_argument("--arm"); ap.add_argument("--field", default="final")
    ap.add_argument("--out"); ap.add_argument("--selftest", action="store_true")
    a = ap.parse_args()
    if a.selftest: return selftest()
    if not a.rows or not a.manifest:
        ap.error("rows and --manifest required (or --selftest)")
    man = {c["qid"]: c for c in json.load(open(a.manifest, encoding="utf-8"))}
    rows = [json.loads(l) for l in open(a.rows, encoding="utf-8") if l.strip()]
    if a.arm: rows = [r for r in rows if r.get("arm") == a.arm]
    seen = set(); per = []
    for r in rows:
        q = r.get("qid")
        if q not in man or q in seen: continue
        seen.add(q)
        m = clip_metrics(man[q]["text"], r.get(a.field) or "", r.get("status"), a.field)
        m.update({"qid": q, "stratum": man[q].get("stratum"), "status": r.get("status"),
                  "asr_ms": r.get("asr_ms"), "cleanup_ms": r.get("cleanup_ms"),
                  "fallback_groups": r.get("fallback_groups")})
        per.append(m)
    missing = sorted(set(man) - seen)
    print(json.dumps(summarize(per, f"all arm={a.arm} field={a.field}"), indent=1))
    for st in sorted({m["stratum"] for m in per if m["stratum"]}):
        print(json.dumps(summarize([m for m in per if m["stratum"] == st], f"stratum={st}")))
    for k in ("asr_ms", "cleanup_ms"):
        v = sorted(m[k] for m in per if isinstance(m.get(k), (int, float)))
        if v: print(json.dumps({k: {"n": len(v), "median": round(statistics.median(v)), "p95": round(v[int(0.95 * (len(v) - 1))])}}))
    print(json.dumps({"scored": len(per), "missing_from_manifest_rows": len(missing), "missing_qids": missing,
                      "status_counts": dict(collections.Counter(r.get("status") for r in rows)),
                      "fallback_groups_total": sum(r.get("fallback_groups") or 0 for r in rows)}))
    if a.out: json.dump(per, open(a.out, "w"), indent=1)
    return 0

if __name__ == "__main__":
    sys.exit(main())
