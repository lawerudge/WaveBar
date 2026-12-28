//! Reconcile independently delivered WinRT metadata, playback ranges and thumbnails.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample { pub raw: i64, pub stamp: Option<i64>, pub duration: i64 }
#[derive(Default)]
pub(super) struct Timeline {
    pub last: Option<Sample>,
    retired: Option<(Sample, Instant)>,
    discontinuity: Option<Instant>,
    // New provider range observed while metadata still names the previous recording.
    candidate:Option<(i64,Instant)>,
    probe_at:Option<Instant>,
    pending: bool,
}
impl Timeline {
    pub fn switch(&mut self, now: Instant) {
        // Some players publish the new range/reset BEFORE their metadata. Do not retire a
        // just-seen discontinuity and then wait forever on a paused track's static sample.
        let range_candidate=self.candidate.take().is_some(); self.probe_at=None;
        let recent_reset=self.discontinuity.take().is_some_and(|at|now.saturating_duration_since(at)<Duration::from_millis(350));
        let early=!range_candidate && recent_reset;
        if !early {
            if let Some(old) = self.last.take() { self.retired = Some((old, now)); }
        } else { self.retired = None; }
        self.pending = !early;
    }
    pub fn changing(&self) -> bool { self.pending }
    pub fn retiring(&self) -> bool { self.retired.is_some() }
    pub fn probing(&self)->bool { self.candidate.is_some_and(|(_,at)|at.elapsed()<Duration::from_secs(2)) }
    pub fn reset_seen_at(&self, now:Instant)->bool {self.probe_at==Some(now) || self.discontinuity==Some(now)}
    pub fn accept(&mut self, s: Sample, now: Instant) -> bool {
        if let Some((old, at)) = self.retired {
            // An unchanging old range cannot be dated by the time WE happened to read it.
            // New duration or a reset is evidence even on players with coarse timestamps.
            if self.pending && old.duration>0 && s.duration<=0 && now.saturating_duration_since(at)<Duration::from_secs(2) {return false;}
            // Some providers keep advancing the old raw time for a few samples even
            // after publishing the next title. It is not a new track at 1:00 simply
            // because the old timeline advanced from 0:59.
            if self.pending && old.raw>3000 && old.duration==s.duration && old.raw.abs_diff(s.raw)<2800 &&
                now.saturating_duration_since(at)<Duration::from_millis(1200){return false;}
            let repeat = old == s;
            if repeat && old.stamp.is_some() {return false;}
            let older = old.duration == s.duration && old.stamp.zip(s.stamp).is_some_and(|(a,b)| b<a) && s.raw>=old.raw;
            if (self.pending || now.saturating_duration_since(at)<Duration::from_secs(3)) && (repeat || older) { return false; }
            if !self.pending && old.stamp.is_none() && now.saturating_duration_since(at)>=Duration::from_secs(3) { self.retired=None; }
        }
        // Do not publish a mixture such as the outgoing title with the incoming track's
        // length and 0:00. Probe for metadata; tolerate legitimate in-track source range
        // corrections by releasing them after a bounded grace period.
        if !self.pending && self.last.is_some_and(|old|old.duration>0 && s.duration>0 &&
            old.duration.abs_diff(s.duration)>1000 && s.raw.saturating_add(1000)<old.raw) {
            let since=match self.candidate {Some((dur,at)) if dur==s.duration=>at,_=>{self.candidate=Some((s.duration,now));self.probe_at=Some(now);now}};
            if now.saturating_duration_since(since)<Duration::from_millis(1800){return false;}
            self.candidate=None;
        }else if self.candidate.is_some_and(|(dur,at)|dur!=s.duration && now.saturating_duration_since(at)>=Duration::from_millis(1800)){self.candidate=None;}
        if self.last.is_some_and(|old| old.duration>0 && s.duration>0 &&
            (old.duration.abs_diff(s.duration)>1000 || s.raw.saturating_add(1000)<old.raw)) {
            self.discontinuity=Some(now);
        }
        self.pending=false; self.last=Some(s); true
    }
}

pub(super) enum CoverRead { Cache(Arc<Art>), Ready(Arc<Art>), Absent, Failed }
#[derive(Default)]
pub(super) struct Cover {
    pub generation:u64,
    pub current:Option<Arc<Art>>, previous:Option<Arc<Art>>,
    empty_reads:u8,
}
impl Cover {
    pub fn switch(&mut self, generation:u64) {
        self.previous = self.current.take().or_else(||self.previous.take());
        self.generation=generation; self.empty_reads=0;
    }
    pub fn pending(&self)->bool {self.current.is_none() && self.empty_reads<2}
    pub fn shown(&self)->Option<Arc<Art>> { self.current.clone().or_else(||self.previous.clone()) }
    pub fn receive(&mut self, generation:u64, read:CoverRead)->Option<bool> {
        if self.generation!=generation {return None;}
        let done=!matches!(read,CoverRead::Cache(_));
        match read {
            CoverRead::Cache(a)|CoverRead::Ready(a)=>{ self.current=Some(a); self.previous=None; self.empty_reads=0; }
            // One null during a track switch can be temporary. Decode/transport failure
            // is not evidence that there is no cover. A positive cache hit wins.
            CoverRead::Absent=>{self.empty_reads=self.empty_reads.saturating_add(1);if self.empty_reads>=2{self.previous=None;}}
            CoverRead::Failed=>self.empty_reads=0,
        }
        Some(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(raw:i64, stamp:i64, duration:i64)->Sample {Sample{raw,stamp:Some(stamp),duration}}
    #[test] fn retired_timeline_is_not_stamped_as_new_recording_or_reapplied() {
        let t=Instant::now();let a=sample(98000,7,130000); let b=sample(8000,8,105000);
        let mut f=Timeline::default();assert!(f.accept(a,t)); f.switch(t);
        for lag in [10,180,2100] {assert!(!f.accept(a,t+Duration::from_millis(lag)));assert!(f.changing());}
        assert!(f.accept(b,t+Duration::from_millis(2120)));assert!(!f.changing());
        assert!(!f.accept(a,t+Duration::from_millis(2150)));assert!(!f.accept(a,t+Duration::from_secs(8)));assert_eq!(f.last,Some(b));
    }
    #[test] fn new_range_can_arrive_first_and_can_be_paused_or_midtrack() {
        let t=Instant::now();let a=sample(128000,4,150000);let b=sample(33000,5,190000);
        let mut f=Timeline::default();assert!(f.accept(a,t));assert!(!f.accept(b,t));assert_eq!(f.last,Some(a));
        let delayed=t+Duration::from_millis(1250);assert!(!f.accept(b,delayed));f.switch(delayed);
        assert!(f.accept(b,delayed));assert_eq!(f.last,Some(b));assert!(!f.changing());
    }
    #[test] fn rapid_track_changes_and_first_sample_with_unchanged_stamp() {
        let t=Instant::now();let a=sample(75000,3,200000);let b=sample(3000,3,200000);
        let mut f=Timeline::default();assert!(f.accept(a,t)); f.switch(t); f.switch(t);
        assert!(!f.accept(a,t));assert!(f.accept(b,t));assert_eq!(f.last,Some(b));
    }
    #[test] fn previous_range_may_continue_advancing_after_new_title_and_no_stale_seek_is_needed() {
        let t=Instant::now();let mut f=Timeline::default();assert!(f.accept(sample(59000,20,139000),t));f.switch(t);
        assert!(!f.accept(sample(60000,21,139000),t+Duration::from_millis(180)));
        assert!(f.accept(sample(0,22,88000),t+Duration::from_millis(500)));assert!(!f.changing());
    }
    #[test] fn correction_with_unchanged_title_releases_in_bounded_time() {
        let t=Instant::now();let mut f=Timeline::default();let corrected=sample(4000,15,160000);
        assert!(f.accept(sample(41000,14,140000),t));assert!(!f.accept(corrected,t));
        assert!(f.probing());assert!(f.accept(corrected,t+Duration::from_millis(1900)));assert!(!f.probing());
    }
    #[test] fn missing_range_does_not_confirm_a_new_track_or_unlock_a_stale_duration() {
        let t=Instant::now();let mut f=Timeline::default();assert!(f.accept(sample(42000,11,190000),t));f.switch(t);
        assert!(!f.accept(sample(0,12,0),t+Duration::from_millis(10)));assert!(f.changing());assert!(f.last.is_none());
        assert!(f.accept(sample(7500,13,220000),t+Duration::from_millis(200)));assert_eq!(f.last.unwrap().duration,220000);
    }
    #[test] fn artwork_rejects_a_b_a_old_generations_and_holds_until_confirmed_absent() {
        fn art(c:u32)->Arc<Art>{Arc::new(Art{side:1,px:vec![c],avg:(0,0,0),palette:[(0,0,0);2]})}
        let a=art(1);let b=art(2);let mut f=Cover::default();f.switch(1);
        assert_eq!(f.receive(1,CoverRead::Ready(a.clone())),Some(true));f.switch(2);f.switch(3);
        assert_eq!(f.receive(1,CoverRead::Ready(b.clone())),None);
        assert_eq!(f.receive(2,CoverRead::Absent),None);assert!(Arc::ptr_eq(&f.shown().unwrap(),&a));
        f.receive(3,CoverRead::Failed);f.receive(3,CoverRead::Absent);assert!(f.shown().is_some());
        f.receive(3,CoverRead::Absent);assert!(f.shown().is_none());
        f.receive(3,CoverRead::Cache(b.clone()));f.receive(3,CoverRead::Failed);assert!(Arc::ptr_eq(&f.shown().unwrap(),&b));
    }
}
