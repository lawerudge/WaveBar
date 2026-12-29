"""WaveBar local batch translator. One UTF-8 JSON request on stdin, one response.
Local Argos model data only. No installation, model fetch, server, or telemetry.
See THIRD-PARTY-NOTICES.txt in this directory for upstream attributions.
"""
import gc
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
LIMIT = 1048576
LANGUAGES = frozenset(("ru", "en", "ja", "uk", "pl", "de", "zh", "es", "fr"))

def route_for(src, dst):
    # The only legal model directories are catalogued English edges. Never
    # concatenate an input into a path before the exact allowlist check.
    if src not in LANGUAGES or dst not in LANGUAGES or src == dst:
        return None
    if src == "en" or dst == "en":
        return (src + "-" + dst,)
    return (src + "-en", "en-" + dst)

class Refusal(Exception):
    pass

def fail(code):
    raise Refusal(code)

def read_request():
    raw = sys.stdin.buffer.read(LIMIT + 1)
    if not raw or len(raw) > LIMIT:
        fail("invalid")
    try:
        req = json.loads(raw.decode("utf-8", "strict"))
    except (ValueError, RecursionError):
        fail("invalid")
    if (type(req) is not dict or type(req.get("version")) is not int
            or req["version"] != 1):
        fail("invalid")
    src, dst, rows = (req.get(k) for k in ("source", "target", "texts"))
    if (type(src) is not str or type(dst) is not str or type(rows) is not list
            or not 1 <= len(rows) <= 512
            or any(type(s) is not str or len(s) > 8192 for s in rows)
            or sum(map(len, rows)) > 130000):
        fail("invalid")
    try:
        for s in rows:
            s.encode("utf-8", "strict")
    except UnicodeEncodeError:
        fail("invalid")
    route = route_for(src, dst)
    if route is None:
        fail("unsupported")
    return route, rows

def translate_direction(direction, rows):
    import ctranslate2
    import sentencepiece

    base = ROOT / "models" / direction
    metadata = json.loads((base / "metadata.json").read_text(encoding="utf-8"))
    src, dst = direction.split("-")
    if metadata.get("from_code") != src or metadata.get("to_code") != dst:
        fail("unavailable")
    prefix = metadata.get("target_prefix") or ""
    if not isinstance(prefix, str) or len(prefix) > 100:
        fail("unavailable")
    # SentencePiece's native Windows filename API cannot open some non-ASCII
    # or verbatim paths. Let Python's wide-character file API read the small
    # pinned tokenizer, then use the native serialized-protobuf API.
    def tokenizer(path):
        with path.open("rb") as f:
            proto = f.read(8 * 1024 * 1024 + 1)
        if not proto or len(proto) > 8 * 1024 * 1024:
            fail("unavailable")
        return sentencepiece.SentencePieceProcessor(model_proto=proto)
    shared = base / "sentencepiece.model"
    if shared.is_file():
        source_sp = target_sp = tokenizer(shared)
    elif (base / "source.spm").is_file() and (base / "target.spm").is_file():
        source_sp, target_sp = tokenizer(base / "source.spm"), tokenizer(base / "target.spm")
    else:
        fail("unsupported")
    unique = tuple(dict.fromkeys(s.strip() for s in rows if s.strip()))
    if not unique:
        return list(rows)

    # Keep one answer per input row. Split unusually long lines into bounded
    # token segments instead of relying on the engine's silent truncation limit.
    segments, bounds = [], []
    for line in unique:
        pieces = source_sp.encode(line, out_type=str)
        if not pieces:
            fail("unavailable")
        start = len(segments)
        segments.extend(pieces[i:i+192] for i in range(0, len(pieces), 192))
        bounds.append((start, len(segments)))

    engine = ctranslate2.Translator(
        str(Path("models") / direction / "model"), device="cpu", compute_type="auto",
        inter_threads=1, intra_threads=2)
    try:
        predicted = engine.translate_batch(
            segments, target_prefix=[[prefix] for _ in segments] if prefix else None,
            replace_unknowns=True, max_batch_size=640, batch_type="tokens",
            beam_size=2, num_hypotheses=1, length_penalty=0.2,
            max_input_length=192, max_decoding_length=384)
        if len(predicted) != len(segments):
            fail("unavailable")
        decoded = []
        for result in predicted:
            toks = result.hypotheses[0]
            if prefix and toks[:1] == [prefix]:
                toks = toks[1:]
            decoded.append(target_sp.decode_pieces(toks).replace("\u2581", " ").strip())
        outputs = {}
        for line, (a, b) in zip(unique, bounds):
            rendered = " ".join(decoded[a:b]).strip()
            if not rendered:
                fail("unavailable")
            outputs[line] = rendered
        return [outputs[s.strip()] if s.strip() else s for s in rows]
    finally:
        del engine

def run():
    route, rows = read_request()
    # Native engines accept this fixed ASCII relative model path even if the
    # verified installation directory contains Unicode or Windows verbatim names.
    os.chdir(ROOT)
    row_count = len(rows)
    for direction in route:
        rows = translate_direction(direction, rows)
        if len(rows) != row_count or any(type(s) is not str or len(s) > 32768 for s in rows) or sum(map(len, rows)) > 524288:
            fail("unavailable")
        gc.collect()
    return {"version":1, "provider":"Argos", "translations":rows}

def main():
    try:
        result = run()
    except Refusal as exc:
        code = exc.args[0]
        result = {"version":1, "error":{"code":code, "message":{
            "invalid":"Invalid batch.", "unsupported":"Language pair not bundled.",
            "unavailable":"Local model unavailable."}[code]}}
    except Exception:
        result = {"version":1, "error":{"code":"unavailable","message":"Local model unavailable."}}
    data = json.dumps(result, ensure_ascii=False, separators=(",",":")).encode("utf-8")
    if len(data) > 2 * LIMIT:
        data = b'{"version":1,"error":{"code":"invalid","message":"Result too large."}}'
    sys.stdout.buffer.write(data + b"\n")
    sys.stdout.buffer.flush()

if __name__ == "__main__":
    main()
