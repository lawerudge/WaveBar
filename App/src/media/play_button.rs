//! Round card button only. Dispatch to the exact published session, independently
//! of (potentially slow) metadata/cover reads. An intent is feedback, not playback state.
use super::*;
use std::sync::Mutex;

// Do not display an unconfirmed state indefinitely. A newer absolute intent
// may still be queued behind a slow provider call; keep that request eligible
// for a bounded time without continuing to present it as confirmed playback.
const RESPONSE: Duration = Duration::from_millis(1100);
const MAX_QUEUED: Duration = Duration::from_secs(3);
type Apply = dyn Fn(bool, &dyn Fn() -> bool) -> bool + Send + Sync;
type Job = (Route, u64, bool);
#[derive(Clone, Copy)]
struct Intent { id: u64, want: bool, at: Instant, accepted: Option<Instant> }
#[derive(Default)]
struct State { closed: bool, seq: u64, pending: Option<Intent> }
struct Inner { state: Mutex<State>, tx: Sender<Job>, apply: Box<Apply> }
#[derive(Clone)]
pub(crate) struct Route(Arc<Inner>);
impl Route {
    fn new(tx: Sender<Job>, apply: Box<Apply>) -> Self {
        Self(Arc::new(Inner { state: Default::default(), tx, apply }))
    }
    fn live(i: Intent, now: Instant) -> bool { now.saturating_duration_since(i.at) < RESPONSE }
    pub(crate) fn display(&self, actual: bool, now: Instant) -> bool {
        self.0.state.lock().ok().and_then(|s| s.pending.filter(|i| !s.closed && Self::live(*i,now)))
            .map_or(actual, |i|i.want)
    }
    pub(crate) fn click(&self, actual: bool, now: Instant) -> bool {
        let Ok(mut s) = self.0.state.lock() else { return false; };
        if s.closed { return false; }
        let want = !s.pending.filter(|i|Self::live(*i,now)).map_or(actual, |i|i.want);
        s.seq=s.seq.wrapping_add(1); let id=s.seq;
        s.pending=Some(Intent { id, want, at:now, accepted:None });
        if self.0.tx.send((self.clone(),id,want)).is_err() { s.pending=None; return false; }
        true
    }
    fn current_at(&self,id:u64,now:Instant) -> bool {
        self.0.state.lock().is_ok_and(|s|!s.closed && s.pending.is_some_and(|i|
            i.id==id && now.saturating_duration_since(i.at)<MAX_QUEUED))
    }
    fn current(&self,id:u64)->bool{self.current_at(id,Instant::now())}
    fn finish(&self,id:u64,accepted:bool,now:Instant) {
        if let Ok(mut s)=self.0.state.lock() {
            if let Some(i)=s.pending.as_mut().filter(|i|i.id==id) {
                if accepted { i.accepted=Some(now); } else { s.pending=None; }
            }
        }
    }
    fn observe(&self,status:Status,sampled:Instant) {
        if let Ok(mut s)=self.0.state.lock() {
            if s.pending.is_some_and(|i| sampled.saturating_duration_since(i.at)>=MAX_QUEUED ||
                (Some(i.want)==stable_playing(status) && i.accepted.is_some_and(|a|sampled>=a))) { s.pending=None; }
        }
    }
    pub(crate) fn same(&self,other:&Self)->bool{Arc::ptr_eq(&self.0,&other.0)}
    fn close(&self) {
        if let Ok(mut s)=self.0.state.lock() {s.closed=true;s.pending=None;}
    }
    #[cfg(test)]
    pub(crate) fn fixture(f: impl Fn(bool) -> bool + Send + Sync + 'static) -> Self {
        let (tx,rx)=std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || for (r,id,want) in rx {
            if r.current(id) { let ok=(r.0.apply)(want,&||r.current(id)); r.finish(id,ok,Instant::now()); }
        });
        Self::new(tx,Box::new(move |w,_|f(w)))
    }
}

fn stable_playing(status:Status)->Option<bool>{
    match status {Status::Playing=>Some(true),Status::Paused|Status::Stopped=>Some(false),_=>None}
}

// Queue barrier for a relative-only player: an acknowledged Pause may still report
// Changing before Paused. No subsequent toggle may use that transition as a result.
fn relative_change_confirmed(want:bool,mut read:impl FnMut()->Option<Status>,mut wait:impl FnMut())->bool{
    let start=Instant::now();
    while start.elapsed()<RESPONSE {
        if read().and_then(stable_playing)==Some(want){return true}
        wait();
    }
    false
}

fn send_to_player(s:&Session,want:bool,current:&dyn Fn()->bool)->bool {
    let Ok(info)=s.GetPlaybackInfo() else{return false};
    let Ok(c)=info.Controls() else{return false};
    let absolute=if want {c.IsPlayEnabled()} else {c.IsPauseEnabled()}.unwrap_or(false);
    if !current(){return false}
    let op=if absolute {
        if want {s.TryPlayAsync()} else {s.TryPauseAsync()}
    } else {
        if !c.IsPlayPauseToggleEnabled().unwrap_or(false) {return false}
        let Some(on)=info.PlaybackStatus().ok().and_then(stable_playing) else{return false};
        if on==want{return true}
        if !current(){return false}
        s.TryTogglePlayPauseAsync()
    };
    // Never retry a relative toggle after an error, timeout or unknown result.
    if !op.ok().and_then(bounded).unwrap_or(false) {return false}
    if !absolute {
        // A toggle-only player may acknowledge before changing state. Serialize
        // a following relative request against an observed change, not the ack.
        return relative_change_confirmed(want,
            ||s.GetPlaybackInfo().and_then(|i|i.PlaybackStatus()).ok(),
            ||std::thread::sleep(Duration::from_millis(15)));
    }
    true
}

pub(super) struct Controller {tx:Sender<Job>, track:Option<(ShuffleTrack,Route)>}
impl Controller {
    pub fn new(wake:Weak<Sender<Cmd>>)->Self {
        let (tx,rx)=std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move||{
            if unsafe{RoInitialize(RO_INIT_MULTITHREADED)}.is_err(){return}
            for (route,id,want) in rx {
                if !route.current(id){continue}
                let ok=(route.0.apply)(want,&||route.current(id));
                route.finish(id,ok,Instant::now());
                if let Some(tx)=wake.upgrade(){let _=tx.send(Cmd::Refresh);}
            }
            unsafe{RoUninitialize();}
        });
        Self{tx,track:None}
    }
    pub fn clear(&mut self){if let Some((_,r))=self.track.take(){r.close();}}
    pub fn publish(&mut self,s:&Session,snap:&mut Snapshot,status:Status,status_sampled_at:Instant) {
        if !self.track.as_ref().is_some_and(|(k,_)|k.matches(snap)) {
            self.clear(); let session=s.clone();
            self.track=Some((ShuffleTrack::from_snapshot(snap),Route::new(self.tx.clone(),
                Box::new(move |want,current|send_to_player(&session,want,current)))));
        }
        if let Some((_,r))=&self.track {
            r.observe(status,status_sampled_at);
            snap.card_play=Some(r.clone());
        }
    }
}
impl Drop for Controller{fn drop(&mut self){self.clear();}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn toggle_only_pause_then_play_waits_for_stable_post_ack_states(){
        // Simulate one provider acknowledging each toggle before updating its status.
        // After the first barrier, a queued Play may only act against the stable Pause.
        let mut reported=[Status::Playing,Status::Changing,Status::Paused,
            Status::Opened,Status::Changing,Status::Playing].into_iter();
        assert_eq!(stable_playing(reported.next().unwrap()),Some(true));
        let mut waits=0;
        assert!(relative_change_confirmed(false,||Some(reported.next().unwrap()),||waits+=1));
        assert_eq!(waits,1);
        assert!(relative_change_confirmed(true,||Some(reported.next().unwrap()),||waits+=1));
        assert_eq!(waits,3); assert_eq!(reported.next(),None);
        for unknown in [Status::Closed,Status::Opened,Status::Changing] {assert_eq!(stable_playing(unknown),None)}
        assert_eq!(stable_playing(Status::Stopped),Some(false));

        // Never retire a queued target on an unknown status or on a status that
        // was sampled before acknowledgment and delivered after a slow timeline call.
        let (tx,rx)=std::sync::mpsc::channel::<Job>();
        let r=Route::new(tx,Box::new(|_,_|true));let t=Instant::now();let ack=t+Duration::from_millis(15);
        assert!(r.click(true,t));let(_,id,_)=rx.recv().unwrap();r.finish(id,true,ack);
        for unknown in [Status::Closed,Status::Opened,Status::Changing]{r.observe(unknown,ack);assert!(r.current_at(id,ack))}
        r.observe(Status::Paused,t);assert!(r.current_at(id,ack));
        r.observe(Status::Paused,ack);assert!(!r.current_at(id,ack));
    }
    #[test] fn newest_target_owns_rejection_and_only_a_post_ack_sample_confirms() {
        let (tx,rx)=std::sync::mpsc::channel::<Job>();
        let r=Route::new(tx,Box::new(|_,_|true)); let t=Instant::now();
        assert!(r.click(true,t)); let (_,a,w)=rx.recv().unwrap(); assert!(!w);
        assert!(r.click(true,t)); let (_,b,w)=rx.recv().unwrap(); assert!(w);
        assert!(!r.current(a));assert!(r.current(b));
        r.finish(a,false,t); assert!(r.display(false,t));
        r.observe(Status::Playing,t); assert!(r.display(false,t));
        let ack=t+Duration::from_millis(30);r.finish(b,true,ack);r.observe(Status::Playing,t);
        assert!(r.display(false,ack));
        r.observe(Status::Playing,ack+Duration::from_millis(1));assert!(!r.display(false,ack));
        assert!(r.click(false,ack));let (_,c,_)=rx.recv().unwrap();r.finish(c,false,ack);
        assert!(!r.display(false,ack));
        assert!(r.click(false,ack));let (_,d,_)=rx.recv().unwrap();
        assert!(!r.display(false,ack+RESPONSE));r.observe(Status::Paused,ack+RESPONSE);
        assert!(r.current_at(d,ack+RESPONSE));
        assert!(!r.current_at(d,ack+MAX_QUEUED));
        r.close();assert!(!r.click(true,ack));assert!(!r.display(false,ack));
    }
}
