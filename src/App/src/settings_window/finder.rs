//! The search and profile editor share one row in the preview header.
//! Neither typing nor visiting a page commits a draft.
use super::*;
mod rounded_edit;
const EDIT:i32=7310;
const GO:i32=7311;
const DISMISS:i32=7312;
const TITLE:i32=7313;
// A result in the common header is not a page or a Back destination.
const HEADER:u32=u32::MAX;
const WIDTH_GUIDE:&str="По длине текста · выключите для ручной ширины";
#[derive(Clone)]
struct Entry{page:u32, hwnd:HWND, title:String, terms:String, main:String}
#[derive(Default)]
struct State { naming:bool, open:bool, entries:Vec<Entry>, results:Vec<(u32,HWND,String)>, index:usize, history:Vec<u32>, pending:Option<(u32,HWND)>, guide:Option<&'static str>, width_hint:bool }
pub(super) fn action_label<'a>(class:&str,id:i32,text:&'a str)->Option<&'a str>{
    match id {
        TEXT_SLIDER=>Some("Размер текста"), VERSIONS=>Some("Версия Word Sync"), MONITOR=>Some("Монитор"),
        SONG_EDIT=>Some("Только эта песня"), 7100=>Some("Смещение X, пиксели"), 7101=>Some("Сдвиг, мс · плюс — раньше"),
        _ if class=="BUTTON" && !context_help::is(id) && !(FIRST..FIRST+500).contains(&id)
           && !(CHOICE_START..CHOICE_START+4000).contains(&id) && !text.is_empty()=>Some(text),
        _=>None,
    }
}
thread_local!{static STATE:RefCell<State>=RefCell::new(State::default());}
pub(super) fn is_open()->bool{STATE.with(|s|s.borrow().open)}
pub(super) fn clear(){STATE.with(|v|*v.borrow_mut()=State::default())}
pub(super) fn build(p:&mut Panel){
    let button=WS_TABSTOP.0|BS_OWNERDRAW as u32;
    p.raw_control("STATIC","",TITLE,318,109,170,28,0);
    let edit=p.raw_control("EDIT","",EDIT,498,101,261,46,WS_TABSTOP.0|ES_AUTOHSCROLL as u32);
    unsafe{rounded_edit::attach(edit);}
    p.raw_control("BUTTON","",GO,770,101,412,46,button);
    p.raw_control("BUTTON","×",DISMISS,1192,101,52,46,button);
}
unsafe fn visible(owner:HWND,id:i32,on:bool){
    if let Ok(h)=GetDlgItem(Some(owner),id){set_visible(h,on);}
}
unsafe fn mode(owner:HWND,on:bool){
    for id in [profiles::LABEL,profiles::SELECT,profiles::SAVE]{visible(owner,id,!on);}
    if on{visible(owner,profiles::MANAGE,false);}else{profiles::sync_restore(owner);}
    for id in [EDIT,TITLE,GO,DISMISS]{visible(owner,id,on);}
    visible(owner,NAV_BACK,STATE.with(|v|!v.borrow().history.is_empty()));
}
pub(super) unsafe fn close(owner:HWND){
    STATE.with(|v|v.borrow_mut().open=false);
    mode(owner,false)
}
unsafe fn text(owner:HWND,id:i32,t:&str){
    if let Ok(h)=GetDlgItem(Some(owner),id){let _=SetWindowTextW(h,&HSTRING::from(t));}
}
pub(super) unsafe fn open(owner:HWND,naming:bool){
    clear_width_hint(owner); context_help::hide();
    let entries=if naming{vec![]}else{search_index()};
    STATE.with(|v|{let mut s=v.borrow_mut();s.naming=naming;s.open=true;s.pending=None;s.guide=None;s.entries=entries;});
    text(owner,TITLE,loc::tr(if naming{"Имя профиля"}else{"Поиск  ↑ ↓"}));
    text(owner,EDIT,"");
    mode(owner,true);
    if let Ok(h)=GetDlgItem(Some(owner),EDIT){
        rounded_edit::cue(h,loc::tr(if naming{"Имя профиля"}else{"Поиск"}));
        let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));
    }
    update(owner,0)
}
fn aliases(field:Field)->&'static str{
    match field{
        Field::Click=>"лкм щелчок мышь пауза leftclick click mouse pause",
        Field::Hover=>"наведение плеер альбом hover player album",Field::Obs=>"обс стрим трансляция obs stream broadcast",
        Field::TextGradient=>"градиент активное слово цвет подсветка gradient active word color lyrics",Field::SingleWord=>"показ текста одно слово single word",Field::Shape=>"обложка альбом выключить скрыть cover art shape hide",
        Field::Fx(..)=>"анимация текста появление text animation entrance",Field::InkMode=>"палитра цвет слов palette word color",
        Field::Autostart=>"автозапуск startup autostart",Field::Offset|Field::SongOffset=>"задержка синхронизация sync offset",
        Field::Priority=>"язык оригинал русский lyrics language russian original",
        Field::TranslateTarget=>"язык перевода целевой язык target language translation language translate into",
        Field::ManualWidth=>"ручная ширина строки manual width fixed text width",
        Field::TranslateOnline=>"сеть сетевой онлайн резерв mymemory translation fallback offline online privacy",
        Field::TranslationPack=>"пакеты модели offline model packs downloads",
        Field::TextGlowIntensity=>"интенсивность свечения glow intensity ореол глоу halo intensity",
        Field::TextGlow|Field::TextGlowMode=>"свечение ореол подсветка глоу glow halo active word lyrics text",
        Field::Service=>"источник музыкальный сервис приоритет плеер playback source music service",
        Field::QueueMode=>"следующая песня next track music queue spotify",
        _=>""
    }
}
/// Common phonetic spellings of English UI terms. Keep ordinary Russian in the
/// index too; this is a search synonym table, never a translation of user input.
fn normalize(s:&str)->String{
    let lower=s.to_lowercase().replace('ё',"е");
    lower.split(|c:char|!c.is_alphanumeric()).filter(|w|!w.is_empty()).map(|w|match w {
        "маймемори"|"маймэмори"=>"mymemory","десктоп"|"дэсктоп"|"декстоп"|"десктопа"=>"desktop","виджет"=>"widget","синк"|"синхронизация"=>"sync",
        "транслейт"|"транслэйт"=>"translate","стрим"=>"stream","обс"=>"obs","браузер"=>"browser","плеер"|"плейер"=>"player",
        "спотифай"=>"spotify","караоке"=>"karaoke","шрифт"|"фонт"=>"font","скролл"|"скрол"=>"scroll",
        "плей"|"плэй"=>"play","пауза"=>"pause","ховер"=>"hover","скин"=>"skin","оверлей"=>"overlay","плейлист"|"плэйлист"=>"playlist","кавер"=>"cover","дисплей"=>"display","лкм"=>"leftclick",_=>w
    }).collect::<Vec<_>>().join(" ")
}
fn entry(page:u32,hwnd:HWND,display:String,label:&str,other:&str)->Entry{
    let main=normalize(&format!("{} {}",label,loc::local(1,label)));
    let terms=normalize(&format!("{} {} {}",main,display,other));
    Entry{page,hwnd,title:display,terms,main}
}
unsafe fn search_index()->Vec<Entry>{
    PANEL.with(|v|{let p=v.borrow();let Some(p)=p.as_ref()else{return vec![]};let mut entries=vec![];
        // The finder temporarily occupies this same row. Restore it before
        // focusing its control; never open a list or save a profile on a search.
        for (id,label,aliases) in [
            (profiles::SELECT,"Профиль","профили выбор профиля сменить профиль profiles select profile choose profile"),
            (profiles::SAVE,"Создать профиль","создание профиля новый профиль new profile save profile"),
        ]{
            if let Ok(h)=GetDlgItem(Some(p.hwnd),id){
                entries.push(entry(HEADER,h,loc::tr(label).into(),label,aliases));
            }
        }
        for i in RAIL_ORDER{
            let (group,pages)=&GROUPS[i];
            for &(page,sub) in *pages {
                let title=if pages.len()==1 {loc::tr(group).to_owned()}else{format!("{} · {}",loc::tr(group),loc::tr(sub))};
                let section=match page{
                    MONITORS=>"desktop monitor screen displays рабочий стол монитор экран игры",
                    MODELS_PAGE=>"model downloads offline packages модели пакеты резерв маймемори mymemory",
                    SOURCE_PAGE=>"connections внешние подключения экспериментальные",
                    CARD=>"панель плеера player card",_=>""
                };
                let context=format!("{} {} {} {}",group,loc::local(1,group),sub,loc::local(1,sub));
                // Page names rank alongside group names, ahead of incidental
                // mentions in option lists. Both languages remain searchable.
                let caption=format!("{} {} {} {}",sub,loc::local(1,sub),group,loc::local(1,group));
                entries.push(entry(page,HWND::default(),title.clone(),&caption,&format!("{context} {section}")));
                for b in p.bindings.iter().filter(|b|b.page==page as usize){
                    let display=format!("{title} · {}",loc::tr(&b.label));
                    if page==SOURCE_PAGE{
                        let main=match b.field{Field::QueueMode=>Some(("Очередь Spotify","Spotify queue")),Field::Obs=>Some(("OBS","OBS Studio")),_=>None};
                        if let Some((ru,en))=main{entries.push(entry(page,b.hwnd,display.clone(),ru,en));}
                    }
                    let options=(0..b.items).map(|i|b.item_text(i)).collect::<Vec<_>>().join(" ");
                    let mut e=entry(page,b.hwnd,display,&b.label,&format!("{context} {} {options}",aliases(b.field)));
                    if b.field==Field::TextGlowIntensity{e.main.push_str(" интенсивность свечения glow intensity");}
                    entries.push(e);
                }
                for b in p.bounds.iter().filter(|b|b.page==Some(page as usize)){
                    if let Some(label)=&b.search_label {
                        let display=format!("{title} · {}",loc::tr(label));
                        if b.id==BROWSER_SETUP{entries.push(entry(page,b.hwnd,display.clone(),"Браузер","browser extension расширение"));}
                        let aliases=match b.id{BROWSER_SETUP=>"браузер расширение browser setup extension music music in browser", DOMAINS=>"сайт домены domain domains",OBS_COPY=>"obs ссылка copy link",connections::HELP=>"spotify предзагрузка preloading queue help",_=>""};
                        entries.push(entry(page,b.hwnd,display,label,&format!("{context} {aliases}")));
                    }
                }
            }
        }entries
    })
}
fn lookup(entries:&[Entry],query:&str)->Vec<(u32,HWND,String)>{
    let query=normalize(query);
    let mut matched:Vec<(u8,&Entry)>=entries.iter().filter_map(|e|{
        if query.is_empty(){return e.hwnd.0.is_null().then_some((0,e))}
        if !query.split_whitespace().all(|w|e.terms.contains(w)){return None}
        Some((if e.main.contains(&query){0}else if query.split_whitespace().all(|w|e.main.contains(w)){1}else{2},e))
    }).collect();
    matched.sort_by_key(|(score,_)|*score);
    matched.into_iter().map(|(_,e)|(e.page,e.hwnd,e.title.clone())).collect()
}
unsafe fn update(owner:HWND,step:isize){
    if STATE.with(|v|v.borrow().naming){text(owner,GO,loc::tr("Создать профиль"));return}
    if step==0{
        let Ok(edit)=GetDlgItem(Some(owner),EDIT)else{return};
        let query=window_text(edit);
        STATE.with(|v|{let mut s=v.borrow_mut();s.index=0;s.results=lookup(&s.entries,&query);});
    }
    let label=STATE.with(|v|{
        let mut s=v.borrow_mut();let n=s.results.len();
        if n==0{return loc::tr("Ничего не найдено").to_owned()}
        s.index=(s.index as isize+step).rem_euclid(n as isize) as usize;
        format!("{}/{}  {}",s.index+1,n,s.results[s.index].2)
    });
    text(owner,GO,&label);
}
fn width_controls(owner:HWND)->Option<(HWND,HWND)>{
    PANEL.with(|state|{
        let state=state.try_borrow().ok()?;
        let p=state.as_ref().filter(|p|p.hwnd==owner)?;
        let field=|f|p.bindings.iter().find(|b|b.field==f).map(|b|b.hwnd);
        Some((field(Field::ManualWidth)?,field(Field::AutoWidth)?))
    })
}
fn width_hint_text()->String{
    match loc::current(){
        1|2=>loc::tr(WIDTH_GUIDE).to_owned(),
        // Keep the existing translated labels in the other interface languages.
        _=>format!("{} · {} → {}",loc::tr("По длине текста"),loc::tr("Выключено"),loc::tr("Ширина текста вручную")),
    }
}
unsafe fn width_caption(toggle:HWND,value:&str){
    let _=SetWindowTextW(toggle,&HSTRING::from(value));
    let _=InvalidateRect(Some(toggle),None,false);
}
unsafe fn clear_width_hint(owner:HWND){
    let had=STATE.with(|s|std::mem::take(&mut s.borrow_mut().width_hint));
    if had{
        if let Some((_,toggle))=width_controls(owner){width_caption(toggle,loc::tr("По длине текста"));}
    }
}
unsafe fn focus_result(h:HWND){
    KEYBOARD_FOCUS.with(|f|f.set(true));
    let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));
    let _=InvalidateRect(Some(h),None,false);
}
const GLOW_GUIDE:&str="Включите «Свечение текста», чтобы настроить цвет и интенсивность ореола.";
const INK_GUIDE:&str="Выберите анимацию «Только цвет», чтобы настроить палитру и контраст.";
const EXPRESSION_GUIDE:&str="Включите акценты на словах, чтобы настроить эффект.";
const LOCAL_GUIDE:&str="Режим «Только локальные тексты» отключает эту настройку. Отключите его, если она нужна.";
const TRANSLATE_GUIDE:&str="Включите перевод песен, чтобы выбрать язык перевода или настроить сетевой резерв.";
const SOURCE_GUIDE:&str="В режиме «Выбранные языки» можно указать, какие песни переводить.";
const SAME_LANG_GUIDE:&str="Этот язык уже выбран для перевода. Чтобы переводить с него, выберите другой язык перевода.";
const OWN_COLOR_GUIDE:&str="Выберите «Свой цвет», чтобы открыть палитру свечения.";
fn prerequisite(f:Field,s:&Settings)->Option<(Field,&'static str)>{
    use Field::*;
    Some(match f{
        TextGlowMode|TextGlowIntensity|TextGlowRgb if !s.text_glow=>(TextGlow,GLOW_GUIDE),
        TextGlowRgb if s.text_glow_mode!=2=>(TextGlowMode,OWN_COLOR_GUIDE),
        GradientFirst|GradientLast if s.text_gradient!=2=>(TextGradient,"Выберите «Два цвета», чтобы настроить градиент."),
        LyricStyle|InkMode|InkStrength if s.expression==0=>(Expression,EXPRESSION_GUIDE),
        InkMode|InkStrength if s.lyric_style!=4=>(LyricStyle,INK_GUIDE),
        TranslateMode|TranslateTarget|TranslateSource(_)|TranslationPack|TranslateOnline|Tolerance if s.local_only=>(LocalOnly,LOCAL_GUIDE),
        TranslateTarget|TranslateOnline|TranslateSource(_) if s.translation.mode==0=>(TranslateMode,TRANSLATE_GUIDE),
        TranslateSource(_) if s.translation.mode!=2=>(TranslateMode,SOURCE_GUIDE),
        TranslateSource(i) if i==lyrics::translate::target_for_app(s.translation.target,s.lang) as usize=>(TranslateTarget,SAME_LANG_GUIDE),
        _=>return None,
    })
}
unsafe fn redirect(owner:HWND,target:HWND)->Option<(u32,HWND,&'static str)>{
    if target.0.is_null(){return None}
    let s=draft_values().0;
    PANEL.with(|state|{
        let p=state.try_borrow().ok()?;let p=p.as_ref().filter(|p|p.hwnd==owner)?;
        let f=if GetDlgCtrlID(target)==COLOR_GLOW{Field::TextGlowRgb}
              else if GetDlgCtrlID(target)==COLOR_GRADIENT_FIRST {Field::GradientFirst}
              else if GetDlgCtrlID(target)==COLOR_GRADIENT_LAST {Field::GradientLast}
              else{p.bindings.iter().find(|b|b.hwnd==target)?.field};
        let (required,hint)=prerequisite(f,&s)?;
        let b=p.bindings.iter().find(|b|b.field==required)?;
        Some((b.page as u32,b.hwnd,hint))
    })
}
pub(super) unsafe fn reveal(owner:HWND,now:u32){
    let target=STATE.with(|v|v.borrow_mut().pending.take().filter(|(page,_)|*page==now).map(|(_,h)|h));
    let Some(target)=target else{return};
    if let Some((_,toggle))=width_controls(owner).filter(|(manual,_)|*manual==target && draft_values().0.auto_width){
        // The editor is intentionally hidden in auto width mode. Explain the
        // prerequisite on the actual switch and let the user decide whether to flip it.
        width_caption(toggle,&width_hint_text());
        STATE.with(|s|s.borrow_mut().width_hint=true);
        focus_result(toggle);
        return;
    }
    // A disabled result on Connections leads to its actual prerequisite, not
    // the navigation rail. Never enable OBS or queue access on the user's behalf.
    let target=if now==SOURCE_PAGE&&!target.0.is_null()&&!windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(target).as_bool(){
        PANEL.with(|state|{let p=state.borrow();let p=p.as_ref()?;
            let f=if GetDlgCtrlID(target)==OBS_COPY{Field::Obs}
                else if p.bindings.iter().any(|b|b.hwnd==target&&b.field==Field::NextLabel){Field::QueueMode}else{return None};
            p.bindings.iter().find(|b|b.field==f).map(|b|b.hwnd)
        }).unwrap_or(target)
    }else{target};
    let focus=if !target.0.is_null()&&IsWindowVisible(target).as_bool()&&windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(target).as_bool(){Some(target)}
        else{GetDlgItem(Some(owner),GROUP_START+page_group(now) as i32).ok()};
    let guide=STATE.with(|v|v.borrow_mut().guide.take());
    if let Some(h)=focus{focus_result(h);if h==target{if let Some(hint)=guide{context_help::show(owner,h,hint);}}}
}
pub(super) unsafe fn visit(owner:HWND,dest:u32,remember:bool,target:HWND){
    let route=redirect(owner,target);
    let (dest,target,guide)=route.map_or((dest,target,None),|(page,h,hint)|(page,h,Some(hint)));
    let current=PANEL.with(|v|v.borrow().as_ref().map(|p|p.page));
    if remember{
        if let Some(page)=current.filter(|p|*p!=dest){STATE.with(|v|{let mut s=v.borrow_mut();if s.history.len()>=32{s.history.remove(0);}s.history.push(page);});}
    }
    close(owner);
    STATE.with(|v|{let mut s=v.borrow_mut();s.pending=Some((dest,target));s.guide=guide;});
    if current==Some(dest){
        transition::cancel(owner);
        // Close only a change review; preserve the selected real page.
        close_overlay();
        reveal(owner,dest);
    }else{transition::select(dest);}
}
unsafe fn dismiss(owner:HWND){
    let id=if STATE.with(|v|v.borrow().naming){profiles::SAVE}else{SEARCH};
    close(owner);
    if let Ok(h)=GetDlgItem(Some(owner),id){let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));}
}
unsafe fn submit(owner:HWND){
    if STATE.with(|v|v.borrow().naming){
        if let Ok(edit)=GetDlgItem(Some(owner),EDIT){
            if profiles::create(owner,&window_text(edit)){close(owner)}
        }
        return
    }
    let found=STATE.with(|v|{let s=v.borrow();s.results.get(s.index).cloned()});
    if let Some((page,target,_))=found{
        if page==HEADER{
            // Preserve the current page, Back stack and any unapplied changes.
            transition::cancel(owner);
            close(owner);
            if matches!(GetDlgCtrlID(target),profiles::SELECT|profiles::SAVE) && GetParent(target).ok()==Some(owner){focus_result(target);}
            return;
        }
        visit(owner,page,true,target);
    }
}
pub(super) unsafe fn key(owner:HWND,msg:&MSG)->bool{
    if msg.message!=WM_KEYDOWN{return false}
    if msg.wParam.0==0x4b && GetAsyncKeyState(0x11)<0 && (msg.hwnd==owner||IsChild(owner,msg.hwnd).as_bool()){open(owner,false);return true}
    if !STATE.with(|v|v.borrow().open)||!(msg.hwnd==owner||IsChild(owner,msg.hwnd).as_bool()){return false}
    if msg.wParam.0==27 {dismiss(owner);return true}
    if GetDlgCtrlID(msg.hwnd)!=EDIT{return false}
    match msg.wParam.0{
        13=>submit(owner),38=>update(owner,-1),40=>update(owner,1),_=>return false
    }true
}
pub(super) unsafe fn command(owner:HWND,id:i32,event:usize)->bool{
    if event==0{clear_width_hint(owner);}
    match id{
        EDIT=>{if event==EN_CHANGE as usize && STATE.with(|v|v.borrow().open){update(owner,0)}},
        _ if event!=0=>return false,
        DISMISS=>dismiss(owner),SEARCH=>open(owner,false),GO=>submit(owner),
        NAV_BACK=>{if let Some(page)=STATE.with(|v|v.borrow_mut().history.pop()){visit(owner,page,false,HWND::default())}},
        LINK_COVER=>visit(owner,5,true,HWND::default()), LINK_CLICK=>visit(owner,CARD,true,HWND::default()),
        LINK_WORD|LINK_KARAOKE=>visit(owner,13,true,HWND::default()),LINK_FX=>visit(owner,3,true,HWND::default()),
        LINK_WIDGET=>visit(owner,0,true,HWND::default()),_=>return false
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    // Real native controls, off-screen; no Apply, profile writes or app launch.
    unsafe fn test_panel()->HWND{
        let owner=create_panel(HWND::default()).unwrap();
        SetWindowPos(owner,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
        let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
        owner
    }
    unsafe fn enter_query(owner:HWND,query:&str){
        open(owner,false);
        text(owner,EDIT,query);
        let edit=GetDlgItem(Some(owner),EDIT).unwrap();
        assert!(key(owner,&MSG{hwnd:edit,message:WM_KEYDOWN,wParam:WPARAM(13),..Default::default()}));
    }
    unsafe fn has_focus(h:HWND)->bool{GetFocus()==h||IsChild(h,GetFocus()).as_bool()}

    #[test]
    fn hidden_manual_width_search_focuses_prerequisite_without_changing_it(){
        unsafe{
            let owner=test_panel();
            stage(Field::AutoWidth,1);refresh();
            let (manual,automatic)=width_controls(owner).unwrap();
            let help=GetDlgItem(Some(owner),context_help::MANUAL).unwrap();
            assert!(!IsWindowVisible(help).as_bool());
            let saved=values().0;let before=draft_values().0;
            assert!(before.auto_width&&!IsWindowVisible(manual).as_bool());
            enter_query(owner,"ручная ширина");
            assert!(has_focus(automatic));assert_eq!(window_text(automatic),width_hint_text());
            assert!(draft_values().0==before && values().0==saved);
            assert!(!IsWindowVisible(manual).as_bool(),"search must not switch modes");
            send(automatic,BM_CLICK,WPARAM(0),LPARAM(0));
            assert!(!draft_values().0.auto_width && values().0==saved);
            assert_eq!(window_text(automatic),loc::tr("По длине текста"));
            enter_query(owner,"manual width");
            assert!(IsWindowVisible(manual).as_bool() && has_focus(manual));
            assert!(IsWindowVisible(help).as_bool());
            send(automatic,BM_CLICK,WPARAM(0),LPARAM(0));
            assert!(draft_values().0.auto_width && values().0==saved);
            assert!(!IsWindowVisible(manual).as_bool() && !IsWindowVisible(help).as_bool());
            DestroyWindow(owner).unwrap();
        }
    }

    #[test]
    fn finder_dependency_glow_and_language_focus_the_switch_without_changing_values(){
        unsafe{
            let owner=test_panel();
            stage(Field::TextGlow,0);stage(Field::TranslateMode,0);stage(Field::LocalOnly,0);refresh();
            for (page,field,control,query) in [
                (KARAOKE,Field::TextGlowIntensity,Field::TextGlow,"интенсивность свечения"),
                (KARAOKE,Field::TextGlowIntensity,Field::TextGlow,"glow intensity"),
                (TRANSLATION,Field::TranslateTarget,Field::TranslateMode,"язык перевода")]{
                transition::switch(page);
                let h=|field|PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==field).unwrap().hwnd);
                assert_eq!(lookup(&search_index(),query).first().unwrap().1,h(field));
                let before=draft_values().0;let saved=values().0;
                enter_query(owner,query);
                assert!(has_focus(h(control)),"{query}");assert!(draft_values().0==before && values().0==saved);
            }
            stage(Field::LocalOnly,1);refresh();
            let target=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::TranslateTarget).unwrap().hwnd);
            let route=redirect(owner,target).unwrap();
            assert_eq!(route.0,WORDS);assert_eq!(route.2,LOCAL_GUIDE);assert!(draft_values().0.local_only);
            DestroyWindow(owner).unwrap();
        }
    }

    #[test]
    fn context_help_keyboard_is_nonmodal_and_clears_on_escape_and_navigation(){
        unsafe{
            let owner=test_panel();transition::switch(WORDS);
            let help=GetDlgItem(Some(owner),7361).unwrap();
            let notes=PANEL.with(|p|{
                let p=p.borrow();let p=p.as_ref().unwrap();
                let note=p.bounds.iter().find(|b|b.page==Some(WORDS as usize)&&window_text(b.hwnd)==loc::tr("Сохраняется сразу для этой песни.")).unwrap();
                let pick=p.bounds.iter().find(|b|b.id==VERSIONS).unwrap();
                note.y-pick.y
            });
            assert!((34..55).contains(&notes));
            assert_ne!(loc::local(1,"Сохраняется сразу для этой песни."),"Сохраняется сразу для этой песни.");
            let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(help));
            let before=draft_values().0;
            let key=|v|MSG{hwnd:help,message:WM_KEYDOWN,wParam:WPARAM(v),..Default::default()};
            assert!(context_help::filter(owner,&key(13)));assert!(context_help::open_for_test(help));
            assert!(has_focus(help));assert!(context_help::filter(owner,&key(27)));
            assert!(!context_help::open_for_test(help));
            send(help,BM_CLICK,WPARAM(0),LPARAM(0));assert!(context_help::open_for_test(help));
            transition::switch(KARAOKE);assert!(!context_help::open_for_test(help));
            assert!(draft_values().0==before);
            DestroyWindow(owner).unwrap();
        }
    }

    #[test]
    fn profile_search_restores_header_focus_without_navigation_or_creation(){
        unsafe{
            let owner=test_panel();transition::switch(2);
            let combo=GetDlgItem(Some(owner),profiles::SELECT).unwrap();
            let count=send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0;
            let before=draft_values().0;
            for (query,id) in [("профиль",profiles::SELECT),("profile",profiles::SELECT),
                ("создать профиль",profiles::SAVE),("create profile",profiles::SAVE)]{
                enter_query(owner,query);
                let target=GetDlgItem(Some(owner),id).unwrap();
                assert!(!STATE.with(|s|s.borrow().open) && IsWindowVisible(target).as_bool() && has_focus(target),"{query}");
                assert!(STATE.with(|s|s.borrow().history.is_empty()) && PANEL.with(|s|s.borrow().as_ref().unwrap().page==2));
            }
            assert_eq!(send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0,count);
            assert!(draft_values().0==before);
            DestroyWindow(owner).unwrap();
        }
    }

    #[test]
    fn unified_connections_search_targets_an_action_or_disabled_prerequisite(){
        unsafe{
            let owner=test_panel();transition::switch(SOURCE_PAGE);
            let ctrl=|id|GetDlgItem(Some(owner),id).unwrap();
            let field=|f:Field|PANEL.with(|v|v.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==f).unwrap().hwnd);
            let before=draft_values().0;
            for (q,want) in [("браузер",ctrl(BROWSER_SETUP)),("очередь Spotify",field(Field::QueueMode)),("OBS",field(Field::Obs)),
                ("Свои домены",ctrl(DOMAINS)),("Скопировать ссылку",field(Field::Obs))]{
                enter_query(owner,q);assert!(has_focus(want),"query {q}");assert_eq!(PANEL.with(|v|v.borrow().as_ref().unwrap().page),SOURCE_PAGE);
            }
            assert!(draft_values().0==before);DestroyWindow(owner).unwrap();
        }
    }
    #[test]
    fn translation_target_queries_do_not_open_existing_lyrics_language(){
        unsafe{
            let owner=test_panel();stage(Field::TranslateMode,1);refresh();
            let target=PANEL.with(|s|s.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::TranslateTarget).unwrap().hwnd);
            let before=draft_values().0;
            for query in ["язык перевода","target language"]{
                // Stay on the target page to evaluate focused controls without animation timing.
                transition::switch(TRANSLATION);
                assert!(matches!(lookup(&search_index(),query).first(),Some((page,h,_)) if *page==TRANSLATION && *h==target));
                enter_query(owner,query);
                assert!(has_focus(target) && draft_values().0==before,"{query}");
            }
            DestroyWindow(owner).unwrap();
        }
    }

    #[test]
    fn search_registered_actions_languages_and_phonetics() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe{
            let entries=search_index();
            for text in ["desktop","десктоп","рабочий стол"] {
                assert!(lookup(&entries,text).iter().any(|e|e.0==MONITORS));
            }
            for (query,id) in [("Размер текста",TEXT_SLIDER),("text size",TEXT_SLIDER),("Добавить шрифт",IMPORT_FONT),
                ("add font",IMPORT_FONT),("download all language packs",full_download::BUTTON),("line color",COLOR_LINE)] {
                assert!(lookup(&entries,query).iter().any(|(_,h,_)|!h.0.is_null()&&GetDlgCtrlID(*h)==id),"{query}");
            }
            DestroyWindow(hwnd).unwrap();
        }
    }
    #[test]
    fn search_new_routes_resolves_owned_fields_and_restores_the_original_page() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe{
            {
                let entries=search_index();
                for (query,field,destination) in [
                    ("маймемори",Field::TranslateOnline,MODELS_PAGE),("mymemory",Field::TranslateOnline,MODELS_PAGE),
                    ("music source",Field::Service,SOURCE_PAGE),("обс",Field::Obs,SOURCE_PAGE),
                    ("music queue",Field::QueueMode,SOURCE_PAGE),("форма",Field::Shape,5),
                ]{
                    let ctrl=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==field).unwrap().hwnd);
                    assert!(lookup(&entries,query).iter().any(|(page,h,_)|*page==destination&&*h==ctrl),"{query}");
                }
            }
            visit(hwnd,MODELS_PAGE,true,HWND::default());
            assert!(PANEL.with(|p|p.borrow().as_ref().unwrap().page==MODELS_PAGE));
            command(hwnd,NAV_BACK,0);
            assert!(PANEL.with(|p|p.borrow().as_ref().unwrap().page==0));
            DestroyWindow(hwnd).unwrap();
        }
    }
    #[test]
    fn search_keeps_current_card_and_escape_dismisses_from_result() {
        let hwnd=create_panel(HWND::default()).unwrap();
        transition::switch(CARD);
        unsafe{
            open(hwnd,false);
            let edit=GetDlgItem(Some(hwnd),EDIT).unwrap();SetWindowTextW(edit,w!("лкм")).unwrap();
            submit(hwnd);
            assert!(PANEL.with(|p|p.borrow().as_ref().is_some_and(|p|p.page==CARD && p.expanded_card)));
            open(hwnd,false);
            let button=GetDlgItem(Some(hwnd),GO).unwrap();
            let msg=MSG{hwnd:button,message:WM_KEYDOWN,wParam:WPARAM(27),..Default::default()};
            assert!(key(hwnd,&msg));
            assert!(!STATE.with(|s|s.borrow().open) && IsWindow(Some(hwnd)).as_bool());
            DestroyWindow(hwnd).unwrap();
        }
    }
}
