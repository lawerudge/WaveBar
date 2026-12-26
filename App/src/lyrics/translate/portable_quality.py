"""Fixed WaveBar quality-route dispatcher. The verified v4 worker is retained;
v4's existing runtime and packs never need to be replaced or downloaded again.
There are no network dependencies, user paths, settings, or credentials.
"""
import gc
import importlib.util
import os
import re
import sys
import unicodedata
from pathlib import Path

BASE = Path.cwd().resolve()
SPEC = importlib.util.spec_from_file_location("wavebar_verified_worker", BASE / "worker.py")
legacy = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(legacy)
MODE = sys.argv[1] if len(sys.argv) == 2 else ""
SEPARATE = re.compile(r"(?<=[。！？!?])|(?<=[.])\s+")
def chunks(text):
    # Preserve whole rows and avoid common MT failure that drops the second sentence.
    # Bounded by read_request below. Never split inside a Unicode character.
    return [s.strip() for s in SEPARATE.split(text.strip()) if s.strip()]

def quality_edge(edge, rows):
    import ctranslate2
    import sentencepiece
    import json
    home = BASE / "quality-v1"
    os.chdir(home)
    if edge!="ja-ru":
        legacy.ROOT=home
        return legacy.translate_direction(edge,rows)
    source, target = edge.split("-")
    pack = home / "models" / edge
    meta = json.loads((pack / "metadata.json").read_text(encoding="utf-8"))
    if meta.get("from_code") != source or meta.get("to_code") != target:
        legacy.fail("unavailable")
    def tokenizer(n):
        with (pack / n).open("rb") as f: data=f.read(8*1024*1024+1)
        if not 0 < len(data) <= 8*1024*1024: legacy.fail("unavailable")
        return sentencepiece.SentencePieceProcessor(model_proto=data)
    if (pack/"sentencepiece.model").is_file(): inp=out=tokenizer("sentencepiece.model")
    else: inp,out=tokenizer("source.spm"),tokenizer("target.spm")
    prefix=meta.get("target_prefix") or ""
    if not isinstance(prefix,str) or len(prefix)>100: legacy.fail("unavailable")
    unique=tuple(dict.fromkeys(r.strip() for r in rows if r.strip()))
    pieces,bounds=[],[]
    for line in unique:
        start=len(pieces)
        for sentence in chunks(line):
            toks=inp.encode(sentence,out_type=str)
            if not toks: legacy.fail("unavailable")
            pieces.extend(toks[i:i+192] for i in range(0,len(toks),192))
        if start==len(pieces) or len(pieces)>16384: legacy.fail("unavailable")
        bounds.append((start,len(pieces)))
    if not unique: return list(rows)
    eng=ctranslate2.Translator(str(Path("models")/edge/"model"),device="cpu",compute_type="auto",inter_threads=1,intra_threads=2)
    result=eng.translate_batch(pieces,target_prefix=[[prefix] for _ in pieces] if prefix else None,
        beam_size=4,length_penalty=1.0,replace_unknowns=True,max_batch_size=640,batch_type="tokens",
        num_hypotheses=1,max_input_length=192,max_decoding_length=384)
    if len(result)!=len(pieces): legacy.fail("unavailable")
    decoded=[]
    for rr in result:
        ts=rr.hypotheses[0]
        if prefix and ts[:1]==[prefix]: ts=ts[1:]
        text=out.decode_pieces(ts).replace("\u2581"," ").strip()
        if not text: legacy.fail("unavailable")
        decoded.append(text)
    join="" if target in ("ja","zh") else " "
    done={u:join.join(decoded[a:b]) for u,(a,b) in zip(unique,bounds)}
    return [done[r.strip()] if r.strip() else r for r in rows]

# A pivot is private intermediate data, never a successful target by itself.
# Distinguish an obvious English sentence echo from true cognates, short
# names, loan words and neutral numbers. This cannot identify paraphrased
# English or establish general translation quality.
_ENGLISH = frozenset(("the", "this", "that", "these", "those", "they", "she",
    "we", "you", "your", "their", "our", "there", "with", "without", "not",
    "never", "don't", "doesn't", "didn't", "isn't", "wasn't", "won't", "i'm",
    "you're", "they're", "we're", "i've", "you've", "would", "should"))
def pivot_result(source, middle, final):
    def key(s):
        return "".join(c for c in unicodedata.normalize("NFKC",s).casefold() if c.isalnum())
    if not middle.strip() or not final.strip():
        return ""
    # e.g. Japanese text echoed by both engines; do not let an unrelated
    # output from a second engine excuse a first leg with no English letters.
    if any(c.isalpha() for c in source) and not any("a"<=c<="z" for c in unicodedata.normalize("NFKD",middle).casefold()):
        return ""
    if key(middle)==key(final):
        # A short title/name such as "The Red Lantern" may legitimately be
        # identical in French. Prefer an ambiguous match over deleting a name.
        proper=re.fullmatch(r"The(?: [A-Z][A-Za-z'’-]*){1,4}",middle.strip())
        words=re.findall(r"[a-z]+(?:'[a-z]+)?",middle.casefold().replace("’","'"))
        if not proper and len(words)>=2 and _ENGLISH.intersection(words):
            return ""
    return final

def run():
    base_route,rows=legacy.read_request()
    if MODE not in ("p","pb","bp","pp","bb"): legacy.fail("unsupported")
    src=base_route[0].split("-")[0];dst=base_route[-1].split("-")[-1]
    if len(MODE)==1: edges=(src+"-"+dst,)
    else:
        if src=="en" or dst=="en": legacy.fail("unsupported")
        edges=(src+"-en","en-"+dst)
    original=rows
    count=len(rows)
    middle=None
    for mode,edge in zip(MODE,edges):
        if mode=="p": rows=quality_edge(edge,rows)
        else:
            os.chdir(BASE);legacy.ROOT=BASE
            rows=legacy.translate_direction(edge,rows)
        if len(rows)!=count or any(type(s) is not str or len(s)>32768 for s in rows) or sum(map(len,rows))>524288:
            legacy.fail("unavailable")
        if len(edges)==2:
            if middle is None: middle=rows
            else: rows=[pivot_result(a,b,c) for a,b,c in zip(original,middle,rows)]
        gc.collect()
    return {"version":1,"provider":"Argos","translations":rows}

def convert():
    # The published SHA-256-checked data ZIP is unpacked by the helper. No YAML
    # paths, Python/pickle, shell, or scripts from that ZIP are executed. The
    # pinned MarianConverter uses np.load's allow_pickle=False default.
    import math
    import zipfile
    import numpy as np
    from ctranslate2.converters import MarianConverter
    pack=BASE/"quality-v1"/"models"/"ja-ru"
    os.chdir(pack)
    with zipfile.ZipFile("input.npz") as archive:
        members=archive.infolist()
        if not (1<=len(members)<=1024) or sum(e.file_size for e in members)>500_000_000: raise ValueError("NPZ bounds")
        if len(set(e.filename for e in members))!=len(members): raise ValueError("duplicate array")
        for e in members:
            if not e.filename.endswith(".npy") or e.is_dir() or e.file_size>200_000_000: raise ValueError("not a numeric array")
            with archive.open(e) as f:
                version=np.lib.format.read_magic(f)
                if version not in ((1,0),(2,0)): raise ValueError("unsupported numeric format")
                read=np.lib.format.read_array_header_1_0 if version==(1,0) else np.lib.format.read_array_header_2_0
                shape,_fortran,dtype=read(f)
                if dtype.hasobject or dtype.kind not in "fuib" or len(shape)>8 or any(n<0 for n in shape) or f.tell()+math.prod(shape)*dtype.itemsize!=e.file_size: raise ValueError("unsafe numeric format")
    # Open only the two literal filenames; decoder.yml and dataset-supplied scripts are ignored.
    with np.load("input.npz",allow_pickle=False) as arrays:
        if len(arrays.files)!=len(members): raise ValueError("bad numeric container")
    MarianConverter("input.npz",["vocab.yml"]).convert("model",quantization="int8")
    print("wavebar-model-converted")

legacy.run = run
if __name__=="__main__":
    if MODE=="convert": convert()
    else: legacy.main()
