//! The preference defaults to ON, not permission to transmit lyric text.
//! Only a clear, voluntary decision in an interactive enable flow is persisted.
use super::*;

pub(crate) const KEY:&str="TranslationOnlineConsentV1";
pub(crate) const TITLE:&str="Сетевой резерв (MyMemory)";
pub(crate) const BODY:&str="Перевод сначала выполняется на устройстве. Если он недоступен, MyMemory может получить непереведённые фрагменты песен из сети через интернет. Импортированные файлы не отправляются. Разрешить этот резерв? Его можно отключить в настройках.";
pub(crate) const SAVE_FAILED:&str="Не удалось сохранить выбор сетевого резерва. Сейчас используется только локальный перевод. Проверьте настройку после перезапуска.";

// An older true preference could be the old implicit default; it is not consent.
// Keep all explicit false preferences, including refusal saved by earlier versions.
// Existing installations with active translation get a visible OFF switch unless
// explicitly confirmed. A fresh, not-yet-active translation shows ON by default.
pub(super) fn load(mode:u32, preference:Option<u32>, consent:Option<u32>)->(bool,bool){
    let authorized=consent==Some(1) && preference==Some(1);
    let preferred=preference!=Some(0) && (mode==0 || authorized);
    (preferred,authorized)
}

pub(super) fn allowed(s:Settings)->bool {
    s.translation.mode!=0 && s.translation.online && s.translation_online_consent &&
        !s.local_only && s.show_text && s.text_mode==3
}
pub(super) fn needs_confirmation(s:Settings)->bool{
    s.translation.mode!=0 && s.translation.online && !s.translation_online_consent && !s.local_only
}
pub(super) fn apply(s:&mut Settings,answer:bool){
    s.translation.online=answer;
    s.translation_online_consent=answer;
}
pub(super) fn record(answer:bool)->bool {
    #[cfg(test)]
    { return answer; }
    #[cfg(not(test))]
    {
        if !answer {lyrics::translate::configure_online(false);}
        // Two fields: either false is enough to revoke, and both must persist
        // before any new transmission is authorized.
        set_dword(SKEY,KEY,answer as u32);
        set_dword(SKEY,"TranslationOnlineFallback",answer as u32);
        let c=reg_dword(SKEY,KEY)==Some(answer as u32);
        let p=reg_dword(SKEY,"TranslationOnlineFallback")==Some(answer as u32);
        if !c || !p {
            lyrics::translate::configure_online(false);
            // Nested modal message dispatch must not reopen an old approved gate.
            with_all(|a|apply(&mut a.set,false));
            if let Some(hwnd)=settings_window::window().or_else(||with_app(|a|a.main)){
                settings_window::network_choice_failed(hwnd);
            }
            return false;
        }
        answer
    }
}
pub(super) fn choose(owner:HWND)->bool{
    #[cfg(test)]
    let answer={let _=owner;false};
    #[cfg(not(test))]
    let answer=settings_window::confirm_network_fallback(owner);
    record(answer)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn default_offer_is_on_but_old_true_or_missing_consent_cannot_send(){
        assert_eq!(load(0,None,None),(true,false));
        assert_eq!(load(1,Some(1),None),(false,false));
        assert_eq!(load(2,None,None),(false,false));
        assert_eq!(load(2,None,Some(1)),(false,false));
        assert_eq!(load(1,Some(1),Some(1)),(true,true));
        for mode in [0,1,2]{
            assert_eq!(load(mode,Some(0),None),(false,false));
            assert_eq!(load(mode,Some(0),Some(1)),(false,false));
        }
    }
    #[test]fn only_informed_choice_while_translation_enabled_opens_gate(){
        let mut s=Settings::default();
        assert!(s.translation.online);
        assert!(!allowed(s));
        s.translation.mode=1;
        s.show_text=true;s.text_mode=3;s.local_only=false;
        assert!(needs_confirmation(s));
        assert!(!allowed(s));
        apply(&mut s,true);
        assert!(allowed(s));
        assert!(!needs_confirmation(s));
        s.local_only=true;assert!(!allowed(s));assert!(!needs_confirmation(s));
        s.local_only=false;s.translation.mode=0;assert!(!allowed(s));
        s.translation.mode=1;apply(&mut s,false);assert!(!allowed(s));assert!(!needs_confirmation(s));
        s.translation.online=true;assert!(!allowed(s));assert!(needs_confirmation(s));
    }
}
