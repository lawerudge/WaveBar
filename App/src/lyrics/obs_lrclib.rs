//! OBS-only LRCLIB lookup. It never consumes the desktop lookup/translation
//! result or any other provider. Primary LRCLIB timed fields are not proof of
//! copyright ownership, licensing or the original author's identity.
use super::*;

const VALID_TTL:Duration=Duration::from_secs(15*60);
const MISSING_TTL:Duration=Duration::from_secs(3*60);
const ERROR_TTL:Duration=Duration::from_secs(60);

/// Exact active recording and player-session identity; a reused title alone
/// cannot accept a delayed result from a previous player, track or duration.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Recording {
    track:Track,
    source:String,
    session:u64,
    duration_ms:i64,
}
impl Recording {
    pub(crate) fn from_snapshot(s:&Snapshot,precise:bool)->Option<Self>{
        let mut track=Track::from_snapshot(s)?;
        track.original_only=true;track.priority=0;track.precise=precise;
        Some(Self{track,source:s.source.clone(),session:s.shuffle_session,duration_ms:s.dur_ms})
    }
    pub(crate) fn matches_snapshot(&self,s:&Snapshot)->bool{
        Self::from_snapshot(s,self.track.precise).as_ref()==Some(self)
    }
}

#[derive(Clone)]
struct Candidate {
    id:u64,
    delta_ms:u32,
    track:Track,
    text:Arc<Lyrics>,
}

/// Unforgeable outside this module; the only production constructor follows
/// exact LRCLIB HTTPS decoding and a current generation check.
#[derive(Clone)]
pub(crate) struct View {
    recording:Recording,
    text:Arc<Lyrics>,
    expires:Instant,
}
impl View {
    pub(crate) fn for_recording(&self,recording:&Recording)->Option<Arc<Lyrics>>{
        (!local_only() && self.recording==*recording && self.expires>Instant::now()
            && self.text.is_original_text() && !self.text.local_file
            && self.text.word_origins==word_sync::Origins::LRCLIB)
            .then(||self.text.clone())
    }
}
enum Parsed {Timed(Candidate),Instrumental,Reject}
fn exact_name(a:&str,b:&str)->bool{
    let a=matching::norm(a);let b=matching::norm(b);
    !a.is_empty()&&a==b
}
fn decode_record(row:&JsonObject,track:&Track)->Parsed{
    use windows::Data::Json::JsonValueType as Type;
    let get=|key:&str|row.GetNamedString(&HSTRING::from(key)).unwrap_or_default().to_string_lossy();
    let present=|key:&str|row.HasKey(&HSTRING::from(key)).ok();
    let kind=|key:&str|row.GetNamedValue(&HSTRING::from(key)).and_then(|v|v.ValueType()).ok();
    for key in ["id","duration"]{if kind(key)!=Some(Type::Number){return Parsed::Reject}}
    for key in ["trackName","artistName"]{if kind(key)!=Some(Type::String){return Parsed::Reject}}
    match present("albumName"){
        Some(false) if track.album.trim().is_empty()=>{},
        Some(true) if kind("albumName")==Some(Type::String)=>{},
        _=>return Parsed::Reject,
    }
    for key in ["syncedLyrics","lyricsfile"]{
        match present(key){
            Some(false)=>{},
            Some(true) if matches!(kind(key),Some(Type::String|Type::Null))=>{},
            _=>return Parsed::Reject,
        }
    }
    // Require exact normalized title and full artist, and the known album.
    // The desktop's broad matching tolerance is intentionally not inherited.
    let Ok(duration)=row.GetNamedNumber(windows::core::h!("duration"))else{return Parsed::Reject};
    let delta=(duration-track.duration_s as f64).abs();
    if !duration.is_finite()||duration<=0.||delta>2.
        || !exact_name(&get("trackName"),&track.title)||!exact_name(&get("artistName"),&track.artist)
        || (!track.album.trim().is_empty()&&!exact_name(&get("albumName"),&track.album)){
        return Parsed::Reject;
    }
    let Ok(id)=row.GetNamedNumber(windows::core::h!("id"))else{return Parsed::Reject};
    if !id.is_finite()||id<1.||id.fract()!=0.||id>9_007_199_254_740_991. {return Parsed::Reject}
    // Primary timed fields are accepted from the LRCLIB endpoint; do not
    // parse translated/alternate fields or records explicitly labeled as such.
    // Unknown claimed external providers are rejected even if the response
    // happened to be served through LRCLIB.
    // Distinguish an absent optional key from an unexpected JSON type.
    // Unknown/malformed information must never be treated as absence.
    for key in ["isTranslation","translated","alternateEdition"] {
        match present(key){
            Some(false)=>{},
            Some(true) if kind(key)==Some(Type::Boolean)&&row.GetNamedBoolean(&HSTRING::from(key)).ok()==Some(false)=>{},
            _=>return Parsed::Reject,
        }
    }
    // A reference to a translation/translator is outside this primary lane.
    // Even an ambiguous null/empty/wrong-type extension is not a valid claim.
    for key in ["translationOf","translatedBy"]{
        if present(key)!=Some(false){return Parsed::Reject}
    }
    for key in ["provider","source"]{
        match present(key){
            Some(false)=>{},
            Some(true) if kind(key)==Some(Type::String)&&row.GetNamedString(&HSTRING::from(key)).is_ok_and(|v|v.to_string_lossy().trim().eq_ignore_ascii_case("lrclib"))=>{},
            _=>return Parsed::Reject,
        }
    }
    // These optional timing/instrument flags must be actual JSON booleans.
    for key in ["hasWordSync","instrumental"]{
        match present(key){
            Some(false)=>{},
            Some(true) if kind(key)==Some(Type::Boolean)&&row.GetNamedBoolean(&HSTRING::from(key)).is_ok()=>{},
            _=>return Parsed::Reject,
        }
    }
    if row.GetNamedBoolean(windows::core::h!("instrumental")).unwrap_or(false){return Parsed::Instrumental}
    // Both encodings are primary timed fields of the same LRCLIB object.
    // Never use plainLyrics, remote translations or other providers' marks.
    let mut lyrics=lyricsfile::from_record(row,track).unwrap_or_else(||parse_catalog_lrc(&get("syncedLyrics"),track));
    let limit=track.duration_s*1000+2000;
    if !lyrics.is_original_text()||lyrics.local_file
        ||lyrics.translation_evidence!=TranslationEvidence::Unknown
        ||lyrics.word_origins!=word_sync::Origins::LRCLIB
        ||lyrics.lines.iter().any(|l|l.at_ms<0||l.at_ms>limit)
        ||lyrics.text_rows()==0{return Parsed::Reject;}
    lyrics.variant=if lyrics.has_words(){"Оригинал · Word Sync LRCLIB"}else{"Оригинал · LRCLIB"}.into();
    Parsed::Timed(Candidate{id:id as u64,delta_ms:(delta*1000.).round() as u32,track:track.clone(),text:Arc::new(lyrics)})
}
fn decode_primary(body:&str,track:&Track)->Parsed{
    let Ok(row)=JsonObject::Parse(&HSTRING::from(body)) else{return Parsed::Reject};
    decode_record(&row,track)
}
fn same_primary_text(a:&Lyrics,b:&Lyrics)->bool{
    let rows=|l:&Lyrics|l.lines.iter().filter(|r|!r.text.trim().is_empty()).map(|r|matching::norm(&r.text)).collect::<Vec<_>>();
    rows(a)==rows(b)
}
fn prefer_precision(base:&Candidate,other:&Candidate)->bool {
    // A richer result must corroborate all primary text rows. Do not mix
    // another record's word marks into the current recording.
    same_primary_text(&base.text,&other.text)
        && other.text.coverage()>base.text.coverage()
}
fn decode_search(body:&str,track:&Track,first:Option<Candidate>)->Option<Candidate>{
    let Ok(rows)=JsonArray::Parse(&HSTRING::from(body))else{return first};
    let mut best=first.clone();let mut ambiguous=false;
    for n in 0..rows.Size().unwrap_or(0).min(50){
        let Ok(row)=rows.GetObjectAt(n)else{continue};
        let Parsed::Timed(candidate)=decode_record(&row,track)else{continue};
        if let Some(first)=first.as_ref(){
            if prefer_precision(first,&candidate)
                && best.as_ref().is_none_or(|old|candidate.text.coverage()>old.text.coverage())
                {best=Some(candidate);}
            continue;
        }
        match best.as_ref() {
            None=>{best=Some(candidate);ambiguous=false;}
            Some(old) if candidate.id==old.id=>{
                if prefer_precision(old,&candidate){best=Some(candidate);}
            }
            Some(old) if candidate.delta_ms<old.delta_ms=>{
                best=Some(candidate);ambiguous=false;
            }
            Some(old) if candidate.delta_ms==old.delta_ms=>{
                if !same_primary_text(&old.text,&candidate.text){ambiguous=true;}
                else if prefer_precision(old,&candidate){best=Some(candidate);}
            }
            _=>{}
        }
    }
    if ambiguous&&first.is_none(){None}else{best}
}

struct Fetch {text:Option<Candidate>,ttl:Duration}
impl Fetch {
    fn timed(text:Candidate)->Self{Self{text:Some(text),ttl:VALID_TTL}}
    fn missing()->Self{Self{text:None,ttl:MISSING_TTL}}
    fn error(delay:Option<Duration>)->Self{Self{text:None,ttl:delay.unwrap_or(ERROR_TTL).max(ERROR_TTL)}}
}
fn get_path(track:&Track)->String{
    format!("/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
        encode(&track.title),encode(&track.artist),encode(&track.album),track.duration_s)
}
fn search_path(track:&Track)->String{
    let mut path=format!("/api/search?track_name={}&artist_name={}",encode(&track.title),encode(&track.artist));
    if !track.album.is_empty(){path.push_str("&album_name=");path.push_str(&encode(&track.album));}
    path
}
fn fetch_with(track:&Track,mut get:impl FnMut(String)->Result<HttpReply,()>)->Fetch {
    let first=match get(get_path(track)){
        Ok(r) if r.code==200=>match decode_primary(&r.body,track){
            Parsed::Timed(c)=>Some(c),Parsed::Instrumental=>return Fetch::missing(),Parsed::Reject=>None},
        Ok(r) if matches!(r.code,429|503)=>return Fetch::error(r.retry_after),
        Ok(r) if r.code==404=>None,
        Ok(_)|Err(_)=>return Fetch::error(None),
    };
    if first.as_ref().is_some_and(|v|!track.precise||v.text.coverage()==1000){
        return Fetch::timed(first.unwrap());
    }
    match get(search_path(track)){
        Ok(r) if r.code==200=>decode_search(&r.body,track,first).map_or_else(Fetch::missing,Fetch::timed),
        Ok(r) if matches!(r.code,429|503)=>first.map_or_else(||Fetch::error(r.retry_after),Fetch::timed),
        Ok(r) if r.code==404=>first.map_or_else(Fetch::missing,Fetch::timed),
        _=>first.map_or_else(||Fetch::error(None),Fetch::timed),
    }
}
fn fetch(track:&Track,q:&Queue,generation:u64)->Fetch {
    // Existing anonymous HTTPS host pin, shared privacy/rate-limit gate and
    // cancellation apply. No Spotify API, NetEase, BetterLyrics or translation.
    let mut sent=false;
    fetch_with(track,|path|{
        if sent{std::thread::sleep(Duration::from_millis(350));}sent=true;
        if local_only()||cancelled(q,generation){return Err(())}
        http_get_path(Site::Lrclib,path,q,generation)
    })
}
struct ObsReply {track:Track,generation:u64,result:Fetch}
fn worker(queue:Arc<Queue>,tx:Sender<ObsReply>){
    let initialized=unsafe{RoInitialize(RO_INIT_MULTITHREADED).is_ok()};
    loop{
        let Ok(mut pending)=queue.pending.lock()else{break};
        while pending.is_none()&&!queue.stopped.load(Ordering::Acquire){
            let Ok(next)=queue.wake.wait(pending)else{return};pending=next;
        }
        if queue.stopped.load(Ordering::Acquire){break}
        let Some(work)=pending.take()else{continue};drop(pending);
        // Rapid skips coalesce; no backlog or request before the notice gate.
        std::thread::sleep(Duration::from_millis(300));
        if cancelled(&queue,work.generation){continue}
        let result=if local_only(){Fetch::error(None)}else{fetch(&work.track,&queue,work.generation)};
        if !cancelled(&queue,work.generation)
            && tx.send(ObsReply{track:work.track,generation:work.generation,result}).is_err(){break}
    }
    if initialized{unsafe{RoUninitialize()};}
}

pub(crate) struct Client {
    queue:Arc<Queue>,
    rx:Receiver<ObsReply>,
    current:Option<Recording>,
    generation:u64,
    waiting:bool,
    view:Option<View>,
    retry_at:Option<Instant>,
}
impl Client {
    fn bound(queue:Arc<Queue>,rx:Receiver<ObsReply>)->Self{
        Self{queue,rx,current:None,generation:0,waiting:false,view:None,retry_at:None}
    }
    pub(crate) fn new()->Self{
        let queue=Arc::new(Queue::auxiliary());let(tx,rx)=channel();
        let q=queue.clone();std::thread::spawn(move||worker(q,tx));
        Self::bound(queue,rx)
    }
    fn submit(&mut self,recording:Option<Recording>){
        self.current=recording;self.view=None;self.retry_at=None;
        self.generation=self.queue.generation.fetch_add(1,Ordering::AcqRel)+1;
        self.waiting=self.current.is_some();
        if let Ok(mut slot)=self.queue.pending.lock(){
            *slot=self.current.as_ref().map(|r|Pending{generation:self.generation,track:r.track.clone(),retry_words:false});
            self.queue.wake.notify_one();
        }else{self.waiting=false;self.retry_at=Instant::now().checked_add(ERROR_TTL);}
    }
    pub(crate) fn cancel(&mut self){if self.current.is_some(){self.submit(None)}}
    pub(crate) fn current(&mut self,recording:&Recording)->Option<View>{
        if local_only(){self.cancel();return None}
        if self.current.as_ref()!=Some(recording){self.submit(Some(recording.clone()));}
        let now=Instant::now();
        while let Ok(reply)=self.rx.try_recv(){
            if reply.generation!=self.generation||reply.track!=recording.track{continue}
            self.waiting=false;
            let expires=now.checked_add(reply.result.ttl).unwrap_or(now);
            self.retry_at=Some(expires);
            self.view=reply.result.text.filter(|c|c.track==recording.track).map(|c|View{
                recording:recording.clone(),text:c.text,expires
            });
        }
        if !self.waiting&&self.retry_at.is_some_and(|until|until<=now){
            self.submit(Some(recording.clone()));
        }
        self.view.as_ref().filter(|v|v.for_recording(recording).is_some()).cloned()
    }
}
impl Drop for Client{
    fn drop(&mut self){
        self.queue.stopped.store(true,Ordering::Release);
        self.queue.wake.notify_one();
    }
}

#[cfg(test)]
pub(crate) fn fixture_view(recording:&Recording,body:&str,expired:bool)->Option<View>{
    let Parsed::Timed(candidate)=decode_primary(body,&recording.track)else{return None};
    Some(View{recording:recording.clone(),text:candidate.text,expires:if expired{Instant::now()}else{Instant::now()+VALID_TTL}})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn recording()->Recording{
        let mut s=Snapshot::default();s.has_session=true;s.title="QA fictional track".into();s.artist="QA fictional artist".into();s.album="QA fictional album".into();s.source="QA Player".into();s.shuffle_session=10;s.dur_ms=30_000;
        Recording::from_snapshot(&s,true).unwrap()
    }
    fn json()->String{
        r#"{"id":123,"trackName":"QA fictional track","artistName":"QA fictional artist","albumName":"QA fictional album","duration":30,"instrumental":false,"syncedLyrics":"[00:00.00]QA invented row\n[00:10.00]QA next invented row","plainLyrics":"QA NEVER SELECT PLAIN"}"#.into()
    }
    #[test]
    fn primary_record_requires_same_recording_timed_original_and_provenance(){
        let r=recording();let valid=json();
        let Parsed::Timed(c)=decode_primary(&valid,&r.track)else{panic!("exact synthetic primary")};
        assert_eq!(c.id,123);assert_eq!(c.text.lines[0].text,"QA invented row");
        assert_eq!(c.text.word_origins,word_sync::Origins::LRCLIB);
        for bad in [
            valid.replace("QA fictional track","QA different track"),
            valid.replace("QA fictional artist","QA other artist"),
            valid.replace("QA fictional album","QA other album"),
            valid.replace("\"duration\":30","\"duration\":40"),
            valid.replace("\"duration\":30","\"duration\":\"30\""),
            valid.replace("\"albumName\":\"QA fictional album\"","\"albumName\":null"),

            valid.replace("\"id\":123","\"id\":0"),
            valid.replace("\"instrumental\":false","\"instrumental\":true"),
            valid.replace("\"instrumental\":false","\"isTranslation\":true,\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"translatedBy\":\"QA translator\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"provider\":\"NetEase\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"source\":\"BetterLyrics\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"provider\":42,\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"provider\":\"\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"provider\":null,\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"source\":{},\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"translatedBy\":null,\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"translatedBy\":\"\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"translationOf\":[1],\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"isTranslation\":\"false\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"alternateEdition\":0,\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"translated\":{},\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"hasWordSync\":\"true\",\"instrumental\":false"),
            valid.replace("\"instrumental\":false","\"instrumental\":\"false\""),
            valid.replace("[00:00.00]QA invented row\\n[00:10.00]QA next invented row",""),
            valid.replace("[00:10.00]","[10:00.00]"),
        ]{assert!(fixture_view(&r,&bad,false).is_none(),"{bad}");}
        let explicitly_clean=valid.replace("\"instrumental\":false","\"provider\":\"LRCLIB\",\"source\":\"lrclib\",\"isTranslation\":false,\"translated\":false,\"alternateEdition\":false,\"hasWordSync\":false,\"instrumental\":false");
        assert!(fixture_view(&r,&explicitly_clean,false).is_some());
        assert!(fixture_view(&r,&valid,true).unwrap().for_recording(&r).is_none());
        let mut other=r.clone();other.session+=1;
        assert!(fixture_view(&r,&valid,false).unwrap().for_recording(&other).is_none());
        let enhanced=valid.replace("[00:00.00]QA invented row","[00:00.00]<00:00.00>QA <00:01.00>invented <00:02.00>row<00:03.00>");
        let Parsed::Timed(c)=decode_primary(&enhanced,&r.track)else{panic!("synthetic enhanced LRC")};
        assert!(c.text.has_original_words());
    }
    #[test]
    fn transport_is_only_exact_lrclib_get_and_narrow_search_without_other_providers(){
        let r=recording();let mut calls=Vec::new();
        let result=fetch_with(&r.track,|path|{
            calls.push(path.clone());
            assert!(path.starts_with("/api/get?")||path.starts_with("/api/search?"));
            assert!(path.contains("track_name=QA%20fictional%20track")&&path.contains("artist_name=QA%20fictional%20artist"));
            Ok(HttpReply{code:if calls.len()==1{404}else{200},body:format!("[{}]",json()),retry_after:None})
        });
        assert!(result.text.is_some());assert_eq!(calls.len(),2);
        let mut calls=0;
        let result=fetch_with(&r.track,|_|{
            calls+=1;Ok(HttpReply{code:429,body:String::new(),retry_after:Some(Duration::from_secs(300))})
        });assert_eq!(calls,1);assert!(result.text.is_none()&&result.ttl>=Duration::from_secs(300));
        let conflicting=json().replace("\"id\":123","\"id\":124").replace("QA invented row","QA incompatible row");
        assert!(decode_search(&format!("[{},{}]",json(),conflicting),&r.track,None).is_none());
    }
    #[test]
    fn late_replies_never_attach_to_new_session_or_track_and_privacy_cancels(){
        // Pure channel fixture, no worker or HTTP. Restore shared test privacy.
        struct Restore(bool);impl Drop for Restore{fn drop(&mut self){set_local_only(self.0);}}
        let _restore=Restore(local_only());set_local_only(false);
        let q=Arc::new(Queue::auxiliary());let(tx,rx)=channel();let mut client=Client::bound(q,rx);
        let r=recording();assert!(client.current(&r).is_none());let old_gen=client.generation;
        let mut next=r.clone();next.session+=1;
        assert!(client.current(&next).is_none());let new_gen=client.generation;
        let Parsed::Timed(c)=decode_primary(&json(),&r.track)else{panic!("synthetic")};
        tx.send(ObsReply{track:r.track.clone(),generation:old_gen,result:Fetch::timed(c.clone())}).unwrap();
        assert!(client.current(&next).is_none());
        tx.send(ObsReply{track:next.track.clone(),generation:new_gen,result:Fetch::timed(c)}).unwrap();
        assert!(client.current(&next).unwrap().for_recording(&next).is_some());
        set_local_only(true);assert!(client.current(&next).is_none()&&client.current.is_none());
        set_local_only(false);assert!(client.current(&next).is_none());
        client.cancel();assert!(client.view.is_none());
    }
}
