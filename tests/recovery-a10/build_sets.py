#!/usr/bin/env python3
"""Freeze a10 dev (20) + holdout (100) Willow sets. PRIVATE: run locally only.

Selection rule (fixed before any candidate output exists):
- Pair Transcripts/*.json to Recordings via audioURL basename (unquoted).
- Eligible: status == "completed", non-empty text, >=3 words, duration
  (recordingDuration) 2..75 s, words/duration <= 4.5, opus exists.
- Exclude audios in the prior quality manifest (quality-20261212/manifest.json).
- Order: eligible audio basenames sorted, shuffled with random.Random(20261214).
- Stratum (exclusive, in this order):
    technical_hinglish: lang == hinglish_latin (survey.py classifier) OR tech regex hit
    noisy:    snr2_db < 35.6 or floor_db > -47.4
    loud:     speech_db > -8.7 or clip_frac > 0.0005
    quiet:    speech_db < -16.5
    ordinary: else
  (level thresholds = prior corpus quantiles, quality-20261212/scripts/select_stage2.py;
   level stats computed exactly as its decode_levels.py + levels2.py combined.)
- Scan shuffled order, decode each candidate (ffmpeg 1 thread) to a temp WAV,
  compute levels, assign to dev until its quota fills, then holdout, else skip.
  Quotas: dev 4/stratum (20), holdout 20/stratum (100, equal allocation).
- Selected WAVs (16 kHz mono s16) stored dev_wav/ D01.., holdout_wav/ H001...
  Manifests (private, incl. Willow reference text) + TSVs for willow_bench.
- FREEZE.json written last with sha256 of manifests; script refuses to overwrite it.
Resumable: scan_stats.jsonl appends one line per decoded candidate (no text);
reruns skip already-scanned audios.
"""
import hashlib, json, os, random, re, subprocess, sys, urllib.parse, wave
from datetime import datetime, timezone

SEED = 20261214
QUOTA_DEV = {"quiet": 4, "loud": 4, "noisy": 4, "technical_hinglish": 4, "ordinary": 4}
QUOTA_HOLD = {k: 20 for k in QUOTA_DEV}
BASE = os.path.expanduser("~/Library/Application Support/com.seewillow.WillowMac")
REC = os.path.join(BASE, "Recordings")
TD = os.path.join(BASE, "Transcripts")
A10 = "/Users/harshitduggal/side-projects/Superflow/.proof/recovery/a10"
PRIOR = "/Users/harshitduggal/side-projects/Superflow/.proof/quality-20261212/manifest.json"
HINGLISH = set("hai hain nahi nahin kya mujhe mera meri mere tum tumhe aap apna apne karna karo kar raha rahi rahe tha thi the ho hoga hogi ki ka ke ko se bhi yaar acha accha bhai matlab kyunki lekin aur toh wala wali wale abhi kaise kaisa kuch sab bahut bohot jaana jana chahiye sakta sakti kaam pehle baad iska uska yeh woh wo hum humko unko".split())
TECH = re.compile(r"https?://|(?:~/|/)[A-Za-z0-9_.\-]+|\b\w+\.(?i:swift|rs|js|jsx|ts|tsx|py|json|toml|md|yml|yaml|html|css)\b|\b[a-z]+[A-Z][A-Za-z0-9]*\b|\b[A-Za-z_]\w*\(\w*\)|\b(?i:func|struct|impl|enum|git|npm|cargo|swift|rust|python|typescript|javascript|docker|kubernetes|sql|api|json|regex|bug|code|function|variable|debug|deploy)\b")

def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

def classify_lang(text):
    words = re.findall(r"[A-Za-z']+", text.lower())
    dv = sum(1 for ch in text if "ऀ" <= ch <= "ॿ")
    lat = sum(1 for ch in text if ch.isascii() and ch.isalpha())
    if dv > 0 and dv >= lat: return "hindi_deva"
    if dv > 0: return "mixed_script"
    if words and sum(1 for w in words if w in HINGLISH) / len(words) >= 0.12: return "hinglish_latin"
    return "english"

def level_stats(wav):
    import numpy as np
    with wave.open(wav) as w:
        x = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768.0
        sr = w.getframerate()
    n = len(x) // 480
    if n < 3: return {"secs": len(x) / sr}
    f = x[: n * 480].reshape(n, 480)
    db = 20 * np.log10(np.sqrt((f ** 2).mean(axis=1)) + 1e-7)
    live = db[db > -100]
    out = {"secs": len(x) / sr, "clip_frac": float((np.abs(x) >= 0.99).mean()),
           "digital_silence_frac": float((db <= -100).mean())}
    if len(live) >= 10:
        out["floor_db"] = float(np.percentile(live, 10))
        out["speech_db"] = float(np.percentile(live, 90))
        out["snr2_db"] = out["speech_db"] - out["floor_db"]
    return out

def stratum_of(lang, text, lv):
    if lang == "hinglish_latin" or TECH.search(text): return "technical_hinglish"
    if "speech_db" not in lv: return "unclassified"
    if lv["snr2_db"] < 35.6 or lv["floor_db"] > -47.4: return "noisy"
    if lv["speech_db"] > -8.7 or lv.get("clip_frac", 0) > 0.0005: return "loud"
    if lv["speech_db"] < -16.5: return "quiet"
    return "ordinary"

def main():
    freeze = os.path.join(A10, "FREEZE.json")
    if os.path.exists(freeze):
        print("ALREADY FROZEN, refusing to rebuild:", freeze); return 2
    prior_audios = set()
    if os.path.exists(PRIOR):
        for c in json.load(open(PRIOR, encoding="utf-8")):
            if c.get("audio"): prior_audios.add(c["audio"])
    elig = {}
    skipped = {"json": 0, "bad": 0, "no_audio": 0}
    for name in sorted(os.listdir(TD)):
        if not name.endswith(".json"): continue
        skipped["json"] += 1
        try: d = json.load(open(os.path.join(TD, name), encoding="utf-8"))
        except Exception: skipped["bad"] += 1; continue
        if d.get("status") != "completed": continue
        text = (d.get("text") or "").strip()
        dur = float(d.get("recordingDuration") or 0)
        words = len(text.split())
        audio = os.path.basename(urllib.parse.unquote(d.get("audioURL") or ""))
        if not audio or not os.path.isfile(os.path.join(REC, audio)): skipped["no_audio"] += 1; continue
        if not text or words < 3 or not (2.0 <= dur <= 75.0) or words / max(dur, 0.1) > 4.5: continue
        if audio in prior_audios: continue
        elig[audio] = {"audio": audio, "text": text, "dur_meta": round(dur, 3), "words_meta": words,
                       "lang": classify_lang(text), "id": d.get("id")}
    print(f"eligible={len(elig)} skipped={skipped} prior_excluded={len(prior_audios)}", flush=True)
    order = sorted(elig)
    random.Random(SEED).shuffle(order)
    os.makedirs(os.path.join(A10, "dev_wav"), exist_ok=True)
    os.makedirs(os.path.join(A10, "holdout_wav"), exist_ok=True)
    os.makedirs(os.path.join(A10, "scan_tmp"), exist_ok=True)
    scan_path = os.path.join(A10, "scan_stats.jsonl")
    scanned = {}
    selected = []  # dicts with split/qid added
    if os.path.exists(scan_path):
        for line in open(scan_path, encoding="utf-8"):
            r = json.loads(line); scanned[r["audio"]] = r
            if r.get("qid"): selected.append(r)
    need_dev = dict(QUOTA_DEV); need_hold = dict(QUOTA_HOLD)
    for r in selected:
        (need_dev if r["split"] == "dev" else need_hold)[r["stratum"]] -= 1
    print(f"resume: scanned={len(scanned)} selected={len(selected)} need_dev={need_dev} need_hold={need_hold}", flush=True)
    scan_fh = open(scan_path, "a", encoding="utf-8")
    def done(): return all(v <= 0 for v in need_dev.values()) and all(v <= 0 for v in need_hold.values())
    n_decoded = 0
    for audio in order:
        if done(): break
        if audio in scanned: continue
        meta = elig[audio]
        is_tech = meta["lang"] == "hinglish_latin" or bool(TECH.search(meta["text"]))
        if is_tech and need_dev["technical_hinglish"] <= 0 and need_hold["technical_hinglish"] <= 0:
            continue  # text-known stratum already full; do not decode
        tmp = os.path.join(A10, "scan_tmp", os.path.splitext(audio)[0] + ".wav")
        src = os.path.join(REC, audio)
        r = subprocess.run(["nice", "-n", "10", "ffmpeg", "-nostdin", "-loglevel", "error", "-threads", "1",
                            "-y", "-i", src, "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", tmp],
                           capture_output=True)
        n_decoded += 1
        if r.returncode != 0:
            rec = {"audio": audio, "error": "decode_failed", "stderr_tail": r.stderr.decode(errors="replace")[-200:]}
            scan_fh.write(json.dumps(rec) + "\n"); scan_fh.flush(); scanned[audio] = rec; continue
        lv = level_stats(tmp)
        st = stratum_of(meta["lang"], meta["text"], lv)
        rec = {"audio": audio, "stratum": st, "lang": meta["lang"], **lv}
        if st == "unclassified" or (need_dev.get(st, 0) <= 0 and need_hold.get(st, 0) <= 0):
            rec["decision"] = "skip_quota_or_unclassified"
            os.remove(tmp)
        else:
            split = "dev" if need_dev[st] > 0 else "holdout"
            seq = [s for s in selected if s["split"] == split]
            qid = f"D{len([s for s in seq]) + 1:02d}" if split == "dev" else f"H{len(seq) + 1:03d}"
            dst_dir = os.path.join(A10, "dev_wav" if split == "dev" else "holdout_wav")
            dst = os.path.join(dst_dir, f"{qid}.wav")
            os.replace(tmp, dst)
            (need_dev if split == "dev" else need_hold)[st] -= 1
            rec.update({"decision": "selected", "split": split, "qid": qid, "wav": dst,
                        "wav_sha256": sha256(dst), "src_sha256": sha256(src)})
            selected.append(rec)
            print(f"selected {qid} {st} secs={lv.get('secs', 0):.1f} dev_left={sum(v for v in need_dev.values() if v>0)} hold_left={sum(need_hold.values())}", flush=True)
        scan_fh.write(json.dumps(rec) + "\n"); scan_fh.flush(); scanned[audio] = rec
    scan_fh.close()
    print(f"scan done decoded_this_run={n_decoded} total_scanned={len(scanned)} done={done()}", flush=True)
    if not done():
        print("QUOTAS UNFILLED:", need_dev, need_hold); return 1
    # Build manifests (text only here, private dir)
    def build(split):
        rows = sorted([s for s in selected if s["split"] == split], key=lambda s: s["qid"])
        out = []
        for s in rows:
            m = elig[s["audio"]]
            out.append({"qid": s["qid"], "split": split, "stratum": s["stratum"], "lang": s["lang"],
                        "audio": s["audio"], "src_sha256": s["src_sha256"], "wav": s["wav"],
                        "wav_sha256": s["wav_sha256"], "secs": round(s["secs"], 3), "dur_meta": m["dur_meta"],
                        "words_meta": m["words_meta"], "level": {k: s.get(k) for k in ("floor_db", "speech_db", "snr2_db", "clip_frac", "digital_silence_frac")},
                        "text": m["text"]})
        return out
    dev, hold = build("dev"), build("holdout")
    for split, rows in (("dev", dev), ("holdout", hold)):
        sub = os.path.join(A10, split); os.makedirs(sub, exist_ok=True)
        with open(os.path.join(sub, "manifest.json"), "w", encoding="utf-8") as f:
            json.dump(rows, f, ensure_ascii=False, indent=1)
        with open(os.path.join(sub, "manifest.tsv"), "w", encoding="utf-8") as f:
            for r in rows: f.write(f"{r['qid']}\t{r['wav']}\n")
    fr = {"seed": SEED, "frozen_utc": datetime.now(timezone.utc).isoformat(),
          "selection_rule": "see build_sets.py docstring; quotas dev 4/stratum, holdout 20/stratum",
          "eligible": len(elig), "scanned_decoded": len(scanned), "prior_excluded_audios": len(prior_audios),
          "python": sys.version.split()[0],
          "script_sha256": sha256(os.path.abspath(__file__)),
          "counts": {k: {"dev": len([r for r in dev if r["stratum"] == k]), "holdout": len([r for r in hold if r["stratum"] == k]),
                         "dev_secs": round(sum(r["secs"] for r in dev if r["stratum"] == k), 1),
                         "holdout_secs": round(sum(r["secs"] for r in hold if r["stratum"] == k), 1)} for k in QUOTA_DEV},
          "dev_total_secs": round(sum(r["secs"] for r in dev), 1), "holdout_total_secs": round(sum(r["secs"] for r in hold), 1),
          "manifest_sha256": {p: sha256(os.path.join(A10, p)) for p in ("dev/manifest.json", "dev/manifest.tsv", "holdout/manifest.json", "holdout/manifest.tsv")},
          "note": "Frozen before any candidate/candidate-benchmark output. Holdout must not be tuned on."}
    with open(freeze, "w", encoding="utf-8") as f: json.dump(fr, f, indent=1)
    print(json.dumps(fr, indent=1)); return 0

if __name__ == "__main__":
    sys.exit(main())
