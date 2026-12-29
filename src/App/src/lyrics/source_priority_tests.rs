// Fabricated recordings only. These tests run without any network.
use super::*;

fn track()->Track{Track{title:"夜の小道".into(),artist:"Test Singer".into(),album:"Sample".into(),duration_s:18,
    priority:0,original_only:true,precise:true}}
const BASE:&str="[00:01]<00:01>First <00:01.80>glow\n[00:04]Эхо, луны?\n[00:07]青空\n[00:10]Quiet path";
const XML:&str="<tt xmlns='http://www.w3.org/ns/ttml'><body><div>\
<p begin='1s' end='3s'><span begin='1.2s' end='1.5s'>First</span> <span begin='2s' end='3s'>glow</span></p>\
<p begin='4s' end='6s'><span begin='4.1s' end='4.6s'>эхо</span> <span begin='5s' end='6s'>луны</span></p>\
</div></body></tt>";
fn json(field:&str,value:&str)->String{
    let v=value.replace('\\',"\\\\").replace('"',"\\\"").replace('\n',"\\n").replace('\r',"\\r");
    format!(r#"{{"{field}":"{v}"}}"#)
}
fn qrc(body:&str)->String{json("lyrics",&format!("<QrcInfos><Lyric_1 LyricContent=\"{body}\"/></QrcInfos>"))}

#[test]
fn successive_sources_only_fill_verified_gaps_and_never_rename_the_original(){
    let t=track();let mut original=parse_catalog_lrc(BASE,&t);original.variant="Оригинал · Word Sync LRCLIB".into();
    let ttml=regional_candidate(BetterProvider::Ttml,&json("ttml",XML),&t,Some(&original)).unwrap();
    assert_eq!((original.coverage(),ttml.coverage()),(250,500));
    assert_eq!(ttml.lines[0].words,original.lines[0].words); // earlier source wins even though donor differs
    assert_eq!(ttml.lines[1].text,"Эхо, луны?");
    assert_eq!(ttml.lines[1].words,vec![(4100,0),(5000,5)]);
    let body="[ti:夜の小道]\n[ar:Test Singer]\n[1000,2000]First (1100,300)glow(1900,500)\n[7000,1800]青(7100,500)空(8000,550)";
    let qq=regional_candidate(BetterProvider::Qq,&qrc(body),&t,Some(&ttml)).unwrap();
    assert_eq!(qq.coverage(),750);
    assert_eq!(qq.lines[2].words,vec![(7100,0),(8000,1)]);
    assert!(regional_candidate(BetterProvider::Qq,&qrc(&body.replace("Test Singer","Unrelated")),&t,Some(&ttml)).is_none());
    let fourth="[ti:夜の小道]\n[ar:Test Singer]\n[00:01]<00:01.4>First <00:02.2>glow\n[00:10]<00:10.1>Quiet <00:10.8>path";
    let all=regional_candidate(BetterProvider::Kugou,&json("lyrics",fourth),&t,Some(&qq)).unwrap();
    assert_eq!((all.coverage(),all.lines.len(),all.timing_label(0)),(1000,4,"Word Sync"));
    assert_eq!(all.lines[0].words,original.lines[0].words);
    assert_eq!(all.lines[1].words,ttml.lines[1].words);
    assert!(all.has_original_words());assert!(all.keep_word_refresh(&ttml));
    assert!(regional_candidate(BetterProvider::Kugou,&json("lyrics",&fourth.replace("夜の小道","別の曲")),&t,None).is_none());
    assert!(regional_candidate(BetterProvider::Ttml,&json("ttml",XML),&t,Some(&all)).is_none()); // no regress at a retry
}

#[test]
fn line_only_standalone_is_preserved_bad_scores_and_unrelated_lyrics_do_not_enrich_it(){
    let t=track();
    let xml="<tt xmlns='http://www.w3.org/ns/ttml'><body><div><p begin='1s' end='3s'>Plain line</p><p begin='4s' end='7s'>Other line</p></div></body></tt>";
    let simple=regional_candidate(BetterProvider::Ttml,&json("ttml",xml),&t,None).unwrap();
    assert_eq!(simple.lines.len(),2);assert!(!simple.has_words());
    assert_eq!(simple.cue_at(4000).0,Some("Other line"));
    assert!(regional_candidate(BetterProvider::Ttml,&json("ttml",XML),&t,Some(&simple)).is_none());
    let base=parse_catalog_lrc(BASE,&t);
    let weak=json("ttml",XML).replacen('{',"{\"score\":0.30,",1);
    assert!(regional_candidate(BetterProvider::Ttml,&weak,&t,Some(&base)).is_none());
    let alt="<tt xmlns='http://www.w3.org/ns/ttml' xmlns:ttm='http://www.w3.org/ns/ttml#metadata'><body><div ttm:role='x-translation'><p begin='1s' end='3s'><span begin='1s' end='1.5s'>not</span> <span begin='2s' end='2.9s'>original</span></p></div></body></tt>";
    assert!(regional_candidate(BetterProvider::Ttml,&json("ttml",alt),&t,None).is_none());
    let kg=regional_candidate(BetterProvider::Kugou,&json("lyrics","[00:01]Plain line"),&t,None).unwrap();
    assert!(!kg.has_original_words());
    assert!(regional_candidate(BetterProvider::Kugou,&json("lyrics","[00:01]Plain line"),&t,Some(&base)).is_none());
}

#[test]
fn bilingual_queries_reuse_lrclib_and_an_alias_still_requires_artist_version_and_duration(){
    let mut t=track();t.title="夜の小道（Quiet Lane）".into();t.artist="試作歌手 (Test Singer)".into();
    let paths=search_paths(&t);
    assert!(paths.iter().any(|s|s=="/api/search?track_name=Quiet%20Lane&artist_name=Test%20Singer"));
    assert!(paths.len()<=8 && paths.iter().all(|q|q.starts_with("/api/search?")));
    let row=r#"{"trackName":"Quiet Lane","artistName":"Test Singer","duration":18,"syncedLyrics":"[00:01]<00:01>first <00:02>word"}"#;
    assert!(matches!(decode(row,&t),Lookup::Synced(l) if l.has_original_words() && l.timing_label(0)=="Word Sync · LRCLIB"));
    for wrong in [row.replace("Quiet Lane","Quiet Lane (Live)"),row.replace("Test Singer","Another"),row.replace(":18,",":23,")]{
        assert!(matches!(decode(&wrong,&t),Lookup::NotFound));
    }
}

#[test]
fn partial_lyricsfile_keeps_the_complete_line_text_of_the_same_record(){
    let t=track();
    let body=r#"{"trackName":"夜の小道","artistName":"Test Singer","duration":18,"hasWordSync":true,"syncedLyrics":"[00:01]First glow\n[00:04]Second line\n[00:07]Third line","lyricsfile":"lines:\n- text: First glow\n  start_ms: 1000\n  words: [{text: First, start_ms: 1100}, {text: glow, start_ms: 1700}]"}"#;
    let Lookup::Synced(l)=decode(body,&t)else{panic!("lost original")};
    assert_eq!(l.lines.len(),3);assert_eq!(l.lines[0].words,vec![(1100,0),(1700,6)]);
    assert_eq!(l.cue_at(4100).0,Some("Second line"));assert_eq!(l.coverage(),333);
    assert_eq!(l.timing_label(0),"Word Sync · LRCLIB");
}

#[test]
fn actual_lookup_order_stops_on_verified_words_and_preserves_a_line_fallback(){
    use BetterProvider::*;
    let t=track(); let line=Arc::new(parse_catalog_lrc("[00:01]First glow\n[00:04]Эхо, луны?",&t));
    let full=Arc::new(regional_candidate(Ttml,&json("ttml",XML),&t,Some(&line)).unwrap());
    assert_eq!(full.coverage(),1000);
    let noop=|_:&Lookup|{};
    let (out,_)=choose_original((Lookup::Synced(full.clone()),None),true,||true,noop,
        |_,_|panic!("complete original must not query a lower provider"),||panic!("NetEase was unnecessary"));
    assert!(matches!(out,Lookup::Synced(l) if Arc::ptr_eq(&l,&full)));
    let mut trace=Vec::new();
    let (out,_)=choose_original((Lookup::Synced(line.clone()),None),true,||true,noop,|provider,existing|{
        trace.push(provider);assert!(existing.is_some());(None,None)
    },||panic!("line lyrics should not be discarded"));
    assert_eq!(trace,[Ttml,Qq,Kugou]);assert!(matches!(out,Lookup::Synced(l) if Arc::ptr_eq(&l,&line)));
    trace.clear();let mut last_calls=0;
    let (out,_)=choose_original((Lookup::NotFound,None),true,||true,noop,|provider,_|{trace.push(provider);(None,None)},
        ||{last_calls+=1;Some((*line).clone())});
    assert_eq!(trace,[Ttml,Qq,Kugou]);assert_eq!(last_calls,1);
    assert!(matches!(out,Lookup::Synced(l) if !l.has_original_words()));
    let (cancelled,_)=choose_original((Lookup::NotFound,None),true,||false,noop,
        |_,_|panic!("cancelled regional"),||panic!("cancelled last fallback"));
    assert!(matches!(cancelled,Lookup::NotFound));
}
