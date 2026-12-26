"""QA ONLY: compare isolated JA→RU rows vs bounded 4-best reranking with the previous row.
No network/file writes or installation. Run with the isolated copy's portable Python
from its marked translator-v2 directory: python.exe -I -B path/to/context_probe.py
The output is JSON printed to stdout; synthetic lines only.
"""
import json
import math
import os
from pathlib import Path
import time

# Each tuple is one independent two-row scene, not lyrics. The identical
# current row in the first two scenes deliberately must not share a context key.
SCENES=[
 ("older_sister", "姉は駅に向かった。", "先に着いた。", "Older sister arrived first; no new speaker, object or negation.",0,0,3200),
 ("older_brother", "兄は駅に向かった。", "先に着いた。", "Older brother arrived first; no new speaker, object or negation.",0,0,3200),
 ("negation", "赤い灯りが窓に映った。", "朝まで消えなかった。", "Red light reflected in a window; did NOT go out until morning.",0,0,2900),
 ("count", "切符を3枚買った。", "2枚だけ残った。", "Bought three tickets; only two remained (not two were lost).",0,0,4400),
 ("image", "雨がようやく止んだ。", "街の灯りが川で踊っていた。", "Rain stopped; city lights danced in the river, not people or trees.",0,0,3000),
 ("proper_name", "アオイがノートを閉じた。", "まだ一言も話していない。", "Aoi closed a notebook and has not said a word yet.",0,0,3500),
 ("new_section", "姉は駅に向かった。", "先に着いた。", "Section break; MUST retain isolated baseline.",0,1,3200),
 ("long_gap", "兄は駅に向かった。", "先に着いた。", "Long gap; MUST retain isolated baseline.",0,0,12000),
]
def eligible(p,c,dt):
    return p==c and 0<dt<=6000

def main():
    import ctranslate2
    import sentencepiece
    root=Path.cwd()
    quality=root/"quality-v1";pack=quality/"models"/"ja-ru"
    assert (root/"ready").read_bytes()==b"wavebar-argos-win-x64-v2\n"
    assert (quality/"ready").read_bytes()==b"wavebar-local-quality-models-v1\n"
    assert (pack/"ready").read_text(encoding="utf-8").strip()=="wavebar-argos-model-v2:ja-ru:ad601d0959cb408cf02e8c755c02b1dc0e67971ebac88c3b0c9645850617d0f3"
    meta=json.loads((pack/"metadata.json").read_text(encoding="utf-8"))
    assert meta.get("from_code")=="ja" and meta.get("to_code")=="ru"
    prefix=meta.get("target_prefix") or ""
    def tokenizer(n):
        with (pack/n).open("rb") as f: proto=f.read(8*1024*1024+1)
        assert 0<len(proto)<=8*1024*1024
        return sentencepiece.SentencePieceProcessor(model_proto=proto)
    if (pack/"sentencepiece.model").is_file(): inp=out=tokenizer("sentencepiece.model")
    else: inp,out=tokenizer("source.spm"),tokenizer("target.spm")
    os.chdir(quality)
    start=time.perf_counter()
    engine=ctranslate2.Translator("models/ja-ru/model",device="cpu",compute_type="auto",inter_threads=1,intra_threads=2)
    load=time.perf_counter()-start
    def encode(s): return inp.encode(s,out_type=str)
    def predict(rows,n):
        return engine.translate_batch(rows,target_prefix=[[prefix] for _ in rows] if prefix else None,
            beam_size=4,length_penalty=1.0,replace_unknowns=True,max_batch_size=640,batch_type="tokens",
            num_hypotheses=n,max_input_length=192,max_decoding_length=384)
    def bare(pieces):
        return list(pieces[1:] if prefix and pieces[:1]==[prefix] else pieces)
    def text(toks): return out.decode_pieces(bare(toks)).replace("\u2581"," ").strip()
    rows=[];baseline_s=0.0;trial_s=0.0
    for name,p,c,rubric,ps,cs,dt in SCENES:
        begin=time.perf_counter();pp,cp=encode(p),encode(c)
        prev,cur=predict([pp,cp],1)
        first=bare(prev.hypotheses[0]);base=bare(cur.hypotheses[0]);baseline_s+=time.perf_counter()-begin
        chosen=base;rank=0;margin=None;candidates=[];reason="boundary";begin=time.perf_counter()
        if eligible(ps,cs,dt) and max(len(pp)+len(cp),len(first))<=96:
            # Candidate text is ONLY generated from the current input. Nearby text
            # is used to SCORE alternatives, never decoded or split into timestamped output.
            alts=[base]
            for cand in predict([cp],4)[0].hypotheses:
                cand=bare(cand)
                if cand and cand not in alts and len(cand)<=96: alts.append(cand)
            fixed=([prefix] if prefix else [])+first
            # Offset excludes the fixed previous translation from each comparison.
            sub=engine.score_batch([pp+cp for _ in alts],[fixed+alt for alt in alts],
                max_input_length=192,offset=len(fixed))
            scores=[]
            for result in sub:
                probs=list(result.log_probs)
                if not probs or not all(math.isfinite(x) for x in probs): raise ValueError("invalid log probability")
                scores.append(sum(probs)/len(probs))
            ranks=sorted(range(len(alts)),key=lambda i:-scores[i])
            if len(ranks)>1:
                margin=scores[ranks[0]]-scores[ranks[1]]
                if margin>=0.20: rank=ranks[0]
            chosen=alts[rank];reason="probe (not proof of adequacy)"
            candidates=[{"text":text(x),"context_score":round(s,4)} for x,s in zip(alts,scores)]
        trial_s+=time.perf_counter()-begin
        rows.append(dict(id=name,context=p,current=c,goal=rubric,previous_translation=text(first),
            relative_ms=[0,dt],isolated=text(base),trial=text(chosen),rank=rank,
            margin=round(margin,4) if margin is not None else None,decision=reason,candidates=candidates))
    print(json.dumps(dict(route="p: JA→RU direct, pinned Marian 2021-02-18",production=False,
        note="Model scoring is not an accuracy metric; evaluate blinded against each bilingual rubric. Timings are local, not a population benchmark.",
        ctranslate2=ctranslate2.__version__,seconds=dict(model_load=round(load,4),isolated_for_eight_scenes=round(baseline_s,4),
            additional_trial_after_isolated=round(trial_s,4)),scenes=rows),ensure_ascii=True,indent=2))
if __name__=="__main__": main()
