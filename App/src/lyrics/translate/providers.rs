//! Only anonymous MyMemory is a network MT fallback. Its daily quota is
//! independent of ready editions, the local translation engine, and its models.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Problem {
    Cancelled, Unavailable, TimedOut, Quota, Unsupported, Rejected, InvalidReply, NoResult, TooLarge,
}
impl Problem {
    pub(super) fn label(self) -> &'static str { match self {
        Self::Cancelled => "отменено", Self::Unavailable => "нет связи с сервисом",
        Self::TimedOut => "истекло время ожидания", Self::Quota => "исчерпан бесплатный лимит или слишком много запросов",
        Self::Unsupported => "языковая пара не поддерживается", Self::Rejected => "доступ отклонён",
        Self::InvalidReply => "некорректный ответ сервиса", Self::NoResult => "перевод не найден",
        Self::TooLarge => "достигнут лимит одной попытки",
    }}
    fn skip_rest_of_job(self) -> bool {
        matches!(self, Self::Quota | Self::Unsupported | Self::Rejected | Self::Unavailable | Self::TimedOut)
    }
}

pub(super) fn json_string(s:&str)->String{
    use std::fmt::Write;
    let mut out=String::with_capacity(s.len()+2); out.push('"');
    for c in s.chars(){
        match c{
            '"'| '\\'=>{out.push('\\');out.push(c);},
            '\n'=>out.push_str("\\n"),'\r'=>out.push_str("\\r"),'\t'=>out.push_str("\\t"),
            c if c<' '=>{let _=write!(out,"\\u{:04x}",c as u32);},
            _=>out.push(c),
        }
    }
    out.push('"');out
}
fn http_status(code:u32) -> Result<(),Problem> {
    match code {
        200 => Ok(()), 401|403 => Err(Problem::Rejected), 429 => Err(Problem::Quota),
        400|422 => Err(Problem::Unsupported), 408|504 => Err(Problem::TimedOut),
        500..=599 => Err(Problem::Unavailable), _ => Err(Problem::InvalidReply),
    }
}

fn parse_mymemory(body:&str) -> Result<String,Problem> {
    let bad=|_|Problem::InvalidReply;
    let json=JsonObject::Parse(&HSTRING::from(body)).map_err(bad)?;
    let status=HSTRING::from("responseStatus");
    let status=json.GetNamedNumber(&status).ok().map(|n|n as u32)
        .or_else(||json.GetNamedString(&status).ok()?.to_string().trim().parse::<u32>().ok())
        .ok_or(Problem::InvalidReply)?;
    let quota=json.GetNamedBoolean(windows::core::h!("quotaFinished")).unwrap_or(false);
    if quota {return Err(Problem::Quota);}
    http_status(status)?;
    let text=json.GetNamedObject(windows::core::h!("responseData")).map_err(bad)?
        .GetNamedString(windows::core::h!("translatedText")).map_err(bad)?.to_string();
    let up=text.trim_start().to_ascii_uppercase();
    if up.starts_with("MYMEMORY WARNING") || up.contains("DAILY FREE TRANSLATED WORDS LIMIT") || up.contains("YOU USED ALL AVAILABLE FREE TRANSLATIONS") {
        return Err(Problem::Quota);
    }
    if up.starts_with("INVALID LANGUAGE") || up.starts_with("PLEASE SELECT TWO DISTINCT LANGUAGES") {
        return Err(Problem::Unsupported);
    }
    if text.trim().is_empty() || text.len()>8192 {return Err(Problem::NoResult);}
    Ok(text.replace("&#39;","'").replace("&apos;","'").replace("&quot;","\"")
        .replace("&lt;","<").replace("&gt;",">").replace("&amp;","&"))
}

// Anonymous, keyless, read-only fallback. Only source text and supported
// language codes belong in the request; never add a personal identifier.
fn anonymous_query(s:&str,from:&str,to:&str)->Result<String,Problem>{
    let code=|s:&str|s.len()==2 && s.bytes().all(|c|c.is_ascii_lowercase());
    if !code(from)||!code(to)||from==to{return Err(Problem::Unsupported);}
    if s.trim().is_empty()||s.len()>500{return Err(Problem::TooLarge);}
    Ok(format!("/get?q={}&langpair={from}%7C{to}",encode(s)))
}
fn submit(s:&str,from:&str,to:&str,q:&Queue,timeout:u64)->Result<String,Problem>{
    if cancelled(q,0)||local_only(){return Err(Problem::Cancelled);}
    let path=anonymous_query(s,from,to)?;
    let reply=http_bounded(Site::MyMemory,path,q,0,timeout).map_err(|_|Problem::Unavailable)?;
    http_status(reply.code)?;parse_mymemory(&reply.body)
}

pub(super) struct Router<'a>{q:&'a Queue,deadline:Instant,remaining:usize,enabled:bool,halted:bool,used:bool,pub(super) last:Problem}
impl<'a> Router<'a>{
    pub(super) fn new(q:&'a Queue,enabled:bool)->Self{Self{q,deadline:Instant::now()+Duration::from_secs(60),remaining:96,enabled,halted:false,used:false,last:Problem::NoResult}}
    pub(super) fn name(&self)->&'static str{if self.used{"MyMemory"}else{"Translation cache"}}
    pub(super) fn last_name(&self)->&'static str{"MyMemory"}
    pub(super) fn blocked_for(&self)->Option<Duration>{self.enabled.then(||Site::MyMemory.cooldown()).flatten()}
    pub(super) fn translate(&mut self,s:&str,from:&str,to:&str)->Option<String>{self.run(s,from,to,submit)}
    fn run(&mut self,s:&str,from:&str,to:&str,
        send:impl FnOnce(&str,&str,&str,&Queue,u64)->Result<String,Problem>)->Option<String>{
        if cancelled(self.q,0)||local_only(){self.last=Problem::Cancelled;return None;}
        if !self.enabled||self.halted{return None;}
        if self.blocked_for().is_some(){self.last=Problem::Quota;self.halted=true;return None;}
        let left=self.deadline.saturating_duration_since(Instant::now()).as_secs();
        if left==0{self.last=Problem::TimedOut;return None;}
        if self.remaining==0{self.last=Problem::TooLarge;return None;}
        self.remaining-=1;
        let answer=send(s,from,to,self.q,left.min(6));
        if cancelled(self.q,0)||local_only(){self.last=Problem::Cancelled;return None;}
        match answer{
            Ok(text) if !text.trim().is_empty() && text.len()<=8192 && !text.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t'))=>{
                if text.trim()!=s.trim()&&!plausible(&text,to){self.last=Problem::InvalidReply;return None;}
                self.used|=text.trim()!=s.trim();Some(text)
            },
            Ok(_)=>{self.last=Problem::InvalidReply;None},
            Err(problem)=>{self.last=problem;self.halted=problem.skip_rest_of_job();
                // A body-level daily quota may come in HTTP 200 without a
                // Retry-After. Never keep trying the same exhausted daily pool.
                if problem==Problem::Quota&&Site::MyMemory.cooldown().is_none(){Site::MyMemory.backoff(Duration::from_secs(86_400));}
                log(&format!("translation / MyMemory: {}",problem.label()));None}
        }
    }
}
#[cfg(test)]
pub(super) fn test_mymemory(s:&str,from:&str,to:&str,q:&Queue)->Option<String>{submit(s,from,to,q,5).ok()}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mymemory_handles_string_and_numeric_status_without_displaying_errors() {
        let _init=unsafe{RoInitialize(RO_INIT_MULTITHREADED)};
        for status in ["200","\"200\""] {
            let body=format!(r#"{{"responseStatus":{status},"responseData":{{"translatedText":"Синяя птица"}}}}"#);
            assert_eq!(parse_mymemory(&body).unwrap(),"Синяя птица");
        }
        assert_eq!(parse_mymemory(r#"{"responseStatus":200,"quotaFinished":true}"#),Err(Problem::Quota));
        assert_eq!(parse_mymemory(r#"{"responseStatus":"429","responseData":{}}"#),Err(Problem::Quota));
        assert_eq!(parse_mymemory(r#"{"responseStatus":200,"responseData":{"translatedText":"MYMEMORY WARNING: LIMIT"}}"#),Err(Problem::Quota));
        assert_eq!(parse_mymemory("not json"),Err(Problem::InvalidReply));
        // Real quota shape: HTTP 429 + numeric responseStatus + a nonempty
        // translatedText quota warning, with no quotaFinished property.
        assert_eq!(http_status(429),Err(Problem::Quota));
        let quota=r#"{"responseStatus":429,"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY."}}"#;
        assert_eq!(parse_mymemory(quota),Err(Problem::Quota));
    }
    #[test]
    fn only_anonymous_fallback_takes_no_key_contact_or_arbitrary_pair(){
        let path=anonymous_query("birds & birds","en","ru").unwrap();
        assert_eq!(path,"/get?q=birds%20%26%20birds&langpair=en%7Cru");
        assert!(anonymous_query("one","auto","ru").is_err());
        assert!(anonymous_query("one","en","ru&de=x").is_err());
        assert!(anonymous_query(&"鳥".repeat(167),"ja","en").is_err());
        let q=Queue::auxiliary();let mut router=Router::new(&q,false);
        assert!(router.run("unused","en","ru",|_,_,_,_,_|panic!("opt-out must send no text")).is_none());
        q.stopped.store(true,Ordering::Release);let mut router=Router::new(&q,true);
        assert!(router.run("unused","en","ru",|_,_,_,_,_|panic!("stale job sent text")).is_none());
        assert_eq!(router.last,Problem::Cancelled);
    }
    #[test]
    fn private_json_pipe_strings_are_escaped(){
        let _init=unsafe{RoInitialize(RO_INIT_MULTITHREADED)};let input="A\"B\\C\n鳥";
        let object=format!(r#"{{"q":{}}}"#,json_string(input));
        let parsed=JsonObject::Parse(&HSTRING::from(object)).unwrap();
        assert_eq!(parsed.GetNamedString(windows::core::h!("q")).unwrap().to_string(),input);
    }
}
