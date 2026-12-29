//! On-demand explanations. Real tab-stop buttons, one non-activating native tip;
//! no setting is changed, no modal window and no permanent space for paragraphs.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent,TRACKMOUSEEVENT,TME_LEAVE};
use windows::Win32::UI::Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass};
use windows::Win32::UI::Controls::{TOOLTIPS_CLASSW,TTTOOLINFOW,TTF_TRACK,TTF_IDISHWND,TTF_TRANSPARENT,
    TTS_NOPREFIX,TTS_ALWAYSTIP,TTM_ADDTOOLW,TTM_SETMAXTIPWIDTH,TTM_TRACKPOSITION,TTM_TRACKACTIVATE};

pub(super) const MANUAL:i32=7360;
const VERSION:i32=7361;
const GLOW:i32=7362;
const PACK:i32=7363;
const ANCHOR:i32=7364;
const INK_PALETTE:i32=7365;
const INK_CONTRAST:i32=7366;
const TIMING_PRIORITY:i32=7367;
const LINE_TOLERANCE:i32=7368;
const TIMING_HELP:&str="Выберите, как подсвечивать текст: по готовым меткам слов, по расчётному времени слов или целыми строками. Стрелка показывает, что использовать, если меток слов нет.";
const TOLERANCE_HELP:&str="При поиске текста WaveBar сравнивает длительность трека с длительностью найденной версии. Меньший допуск строже отсеивает несовпадения. Он не сдвигает текст во времени.";
const INK_WARNINGS:[(i32,Field,&str);2]=[
    (INK_PALETTE,Field::InkMode,"Только цвет · палитра"),
    (INK_CONTRAST,Field::InkStrength,"Только цвет · контраст"),
];
const WARNING_TITLE:&str="Недоступная настройка";
const NEED_ACCENTS:&str="Включите «Акценты на словах»: выберите любой вариант, кроме «Выключены».";
const NEED_COLOR:&str="В разделе «Анимация слов» выберите «Только цвет».";
const NEED_BOTH:&str="Включите «Акценты на словах», затем в разделе «Анимация слов» выберите «Только цвет».";

// A single source of truth for the two controls and their explanation.
pub(super) fn ink_requirement(s:&Settings)->Option<&'static str>{
    match (s.expression!=0,s.lyric_style==4){
        (true,true)=>None,
        (false,true)=>Some(NEED_ACCENTS),
        (true,false)=>Some(NEED_COLOR),
        (false,false)=>Some(NEED_BOTH),
    }
}
// A warning describes only a disabled setting which the user can unlock.
// Hidden/absent controls, read-only status, and device/track absence do not qualify.
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Target { Bound(Field), Control(i32) }
#[derive(Clone,Copy)]
struct Spec{ id:i32, target:Target, help:Option<i32>, label:&'static str }
const FIELDS:&[(Field,Option<i32>)]=&[
    (Field::ManualWidth,Some(MANUAL)),(Field::TranslateMode,None),
    (Field::TranslationPack,Some(PACK)),(Field::Tolerance,Some(LINE_TOLERANCE)),
    (Field::TranslateTarget,None),(Field::TranslateOnline,None),
    (Field::TranslateSource(0),None),(Field::TranslateSource(1),None),
    (Field::TranslateSource(2),None),(Field::TranslateSource(3),None),
    (Field::TranslateSource(4),None),(Field::TranslateSource(5),None),
    (Field::TranslateSource(6),None),(Field::TranslateSource(8),None),
    (Field::TranslateSource(9),None),
    (Field::BgSpeed,None),(Field::Density,None),(Field::BgSize,None),(Field::Brightness,None),
    (Field::BgColor,None),(Field::Orbits,None),(Field::CoverSpeed,None),
    (Field::Mirror,None),(Field::Ring,None),(Field::CoverFx,None),
    (Field::PauseDuration,None),(Field::IdleDuration,None),(Field::LyricStyle,None),
    (Field::TextGlowMode,Some(GLOW)),(Field::TextGlowIntensity,None),(Field::NextLabel,None),
];
const EXTRA:&[(i32,Option<i32>,&str)]=&[
    (VERSIONS,Some(VERSION),"Версия Word Sync"),
    (OBS_COPY,None,"Скопировать ссылку"),
    (COLOR_LINE,None,"Цвет строки"),(COLOR_WORD,None,"Активное слово"),
];
const BASE:i32=7420;
fn specs()->impl Iterator<Item=Spec>{
    INK_WARNINGS.into_iter().map(|(id,f,label)|Spec{id,target:Target::Bound(f),help:None,label})
        .chain(FIELDS.iter().enumerate().map(|(i,&(f,help))|Spec{id:BASE+i as i32,target:Target::Bound(f),help,label:""}))
        .chain(EXTRA.iter().enumerate().map(|(i,&(id,help,label))|Spec{id:BASE+FIELDS.len() as i32+i as i32,target:Target::Control(id),help,label}))
}
fn spec(id:i32)->Option<Spec>{specs().find(|s|s.id==id)}
pub(super) fn warning(id:i32)->bool{id==INK_PALETTE||id==INK_CONTRAST||(BASE..BASE+(FIELDS.len()+EXTRA.len()) as i32).contains(&id)}
pub(super) fn action_warning(id:i32)->bool{matches!(spec(id).map(|s|s.target),Some(Target::Control(COLOR_LINE|COLOR_WORD)))}

// Use localized templates with the same keys used by the controls themselves.
// The optional additional steps are real prerequisites, not guesses.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Step{
    Enable(&'static str), Disable(&'static str), Choose(&'static str,&'static str),
    Except(&'static str,&'static str), Sentence(&'static str),
}
const LOCAL_TEXTS:&str="В разделе «Тексты песен» выключите «Только локальные тексты».";
const AMBIENT_EFFECT:&str="Включите «Фоновый эффект» или в разделе «Праздничная тема» выберите конкретный праздник.";
const AMBIENT_COLOR:&str="В разделе «Фоновый эффект» выберите любой вариант, кроме «Выключен» и «Снег».";
const OTHER_TARGET:&str="В разделе «На какой язык» выберите другой язык: язык оригинала не может совпадать с языком перевода.";
const IDLE_ANIMATION:&str="В разделе «Когда музыки нет» выберите «Мягкое исчезновение», «Сдвиг с размытием» или «Уменьшение».";
const APPLY:&str="Нажмите «Применить всё».";
const LOCAL_VERSIONS:&str="После включения сетевого поиска для версии Word Sync также нужна текущая песня с доступными вариантами.";
const ENABLE:&str="Включите «{0}».";
const DISABLE:&str="Выключите «{0}».";
const CHOOSE:&str="В разделе «{0}» выберите «{1}».";
const EXCEPT:&str="В разделе «{0}» выберите любой вариант, кроме «{1}».";
impl Step{
    fn localized(self,lang:u32)->String{
        let l=|v:&'static str|loc::local(lang,v);
        match self{
            Self::Enable(a)=>l(ENABLE).replace("{0}",l(a)),
            Self::Disable(a)=>l(DISABLE).replace("{0}",l(a)),
            Self::Choose(a,b)=>l(CHOOSE).replace("{0}",l(a)).replace("{1}",l(b)),
            Self::Except(a,b)=>l(EXCEPT).replace("{0}",l(a)).replace("{1}",l(b)),
            Self::Sentence(a)=>l(a).into(),
        }
    }
}
fn local_steps(steps:&[Step],lang:u32)->String{
    steps.iter().map(|s|s.localized(lang)).collect::<Vec<_>>().join(" ")
}
fn field_steps(f:Field,s:&Settings)->Vec<Step>{
    use Field::*;use Step::*;
    let mut why=Vec::new();
    match f{
        ManualWidth if s.auto_width=>why.push(Disable("По длине текста")),
        TranslateMode|TranslationPack|Tolerance|TranslateTarget|TranslateOnline|TranslateSource(_)=>{
            if s.local_only{why.push(Sentence(LOCAL_TEXTS));}
            match f{
                TranslateTarget|TranslateOnline if s.translation.mode==0=>why.push(Except("Переводить","Выключено")),
                TranslateSource(i)=>{
                    if s.translation.mode!=2{why.push(Choose("Переводить","Выбранные языки"));}
                    if i==lyrics::translate::target_for_app(s.translation.target,s.lang) as usize{why.push(Sentence(OTHER_TARGET));}
                }
                _=>{}
            }
        }
        BgSpeed|Density|BgSize|Brightness if s.ambient==0&&holidays::active(s.holiday)==0=>why.push(Sentence(AMBIENT_EFFECT)),
        BgColor=>{
            if holidays::active(s.holiday)!=0{why.push(Choose("Праздничная тема","Выключена"));}
            if matches!(s.ambient,0|8){why.push(Sentence(AMBIENT_COLOR));}
        }
        Orbits|CoverSpeed|Mirror|Ring|CoverFx=>{
            if !s.cover{why.push(Except("Форма","Выкл."));}
            if f==Orbits&&s.cover_fx!=1{why.push(Choose("Эффект обложки","Орбиты"));}
            if f==CoverSpeed&&s.cover_fx==0{why.push(Except("Эффект обложки","Выключен"));}
        }
        PauseDuration if !s.pause_slide=>why.push(Enable("Скрывать текст на паузе и возвращать слева направо")),
        IdleDuration if matches!(s.idle_behavior,1|2)=>why.push(Sentence(IDLE_ANIMATION)),
        LyricStyle if s.expression==0=>why.push(Sentence(NEED_ACCENTS)),
        InkMode|InkStrength=>if let Some(body)=ink_requirement(s){why.push(Sentence(body));},
        TextGlowMode|TextGlowIntensity if !s.text_glow=>why.push(Enable("Свечение текста")),
        NextLabel if s.queue_mode==0=>why.push(Except("Доступ к очереди","Выключен")),
        _=>{}
    }
    why
}
pub(super) fn field_enabled(f:Field,s:&Settings)->bool{field_steps(f,s).is_empty()}
fn steps(target:Target,s:&Settings,applied:&Settings)->Vec<Step>{
    use Step::*;
    match target{
        Target::Bound(f)=>field_steps(f,s),
        Target::Control(VERSIONS) if applied.local_only=>{
            let mut out=Vec::new();
            if s.local_only{out.push(Sentence(LOCAL_TEXTS));}
            out.extend([Sentence(APPLY),Sentence(LOCAL_VERSIONS)]);out
        }
        Target::Control(OBS_COPY)=>{
            let mut out=Vec::new();
            if !s.obs{out.push(Enable("Выводить виджет в OBS"));}
            if !applied.obs{out.push(Sentence(APPLY));}out
        }
        Target::Control(COLOR_LINE|COLOR_WORD) if s.expression==0=>vec![Sentence(NEED_ACCENTS)],
        _=>Vec::new(),
    }
}
fn target(p:&Panel,spec:Spec)->Option<(HWND,HWND,usize,&str,bool)>{
    match spec.target{
        Target::Bound(f)=>{
            let b=p.bindings.iter().find(|b|b.field==f)?;
            Some((b.hwnd,b.caption,b.page,&b.label,b.check))
        }
        Target::Control(id)=>{
            let b=p.bounds.iter().find(|b|b.id==id)?;
            Some((b.hwnd,HWND::default(),b.page?,spec.label,false))
        }
    }
}
pub(super) fn warning_ink(light:bool)->Rgb{if light{(139,92,28)}else{(224,175,105)}}

const HELP:[(i32,u32,&str,&str);7]=[
    (TIMING_PRIORITY,WORDS,"Приоритет разметки",TIMING_HELP),
    (LINE_TOLERANCE,WORDS,"Допуск для строк",TOLERANCE_HELP),
    (MANUAL,0,"Ширина текста вручную","Задаёт ширину строки в пикселях. Если на панели задач меньше места, строка будет уже."),
    (VERSION,WORDS,"Версия Word Sync","Разные версии текста могут иметь разные метки слов. Сравните долю строк с метками и время первого слова."),
    (GLOW,KARAOKE,"Цвет свечения","Меняет цвет ореола вокруг букв, а не цвет текста или фона. Можно взять оттенок с обложки или выбрать свой."),
    (PACK,MODELS_PAGE,"Загрузка моделей","Определяет, какие языковые пакеты подготовить для перевода без интернета. Сетевой резерв включается отдельно."),
    (ANCHOR,MONITORS,"Привязка","Задаёт точку на панели задач, от которой отсчитывается горизонтальное смещение виджета."),
];
pub(super) fn is(id:i32)->bool{(MANUAL..=ANCHOR).contains(&id)||matches!(id,TIMING_PRIORITY|LINE_TOLERANCE)||warning(id)}
pub(super) fn build(p:&mut Panel,page:u32){
    for &(id,_,label,body) in HELP.iter().filter(|r|r.1==page) {
        build_help(p,page,id,label,body);
    }
}
fn build_help(p:&mut Panel,page:u32,id:i32,label:&str,body:&str){
    let (caption,control)=if id==VERSION{
        let control=unsafe{GetDlgItem(Some(p.hwnd),VERSIONS)}.unwrap_or_default();
        let caption=p.bounds.iter().find(|b|b.page==Some(page as usize)&&b.id==0&&window_text(b.hwnd)==loc::tr(label)).map(|b|b.hwnd);
        (caption,control)
    }else{
        let field=match id{MANUAL=>Field::ManualWidth,GLOW=>Field::TextGlowMode,PACK=>Field::TranslationPack,TIMING_PRIORITY=>Field::LyricTiming,LINE_TOLERANCE=>Field::Tolerance,_=>Field::Anchor};
        let Some(b)=p.bindings.iter().find(|b|b.field==field)else{return};(Some(b.caption),b.hwnd)
    };
    let name=format!("{}: {}. {}",loc::tr("Справка"),loc::tr(label),loc::tr(body));
    place(p,id,caption,control,&name);
}
pub(super) fn build_warnings(p:&mut Panel){
    for spec in specs(){
        let Some((ctrl,caption,page,label,check))=target(p,spec)else{continue};
        let name=format!("{}: {}",loc::tr(WARNING_TITLE),loc::tr(label));
        p.building=Some(page);
        let h=if let Some(help)=spec.help{
            // The existing question mark is restored whenever the control is unlocked.
            p.bounds.iter().find(|b|b.id==help).map(|b|(b.x,b.y,b.w,b.h)).map(|(x,y,w,h)|
                p.raw_control("BUTTON",&name,spec.id,x-SIDE,y,w,h,WS_TABSTOP.0|BS_OWNERDRAW as u32))
        }else if check||matches!(spec.target,Target::Control(_)){
            let Some(b)=p.bounds.iter().find(|b|b.hwnd==ctrl)else{continue};
            let x=if check{b.x+b.w-74}else if spec.target==Target::Control(OBS_COPY){b.x-32}else{b.x+10};
            let y=b.y+(b.h-25)/2;
            Some(p.raw_control("BUTTON",&name,spec.id,x-SIDE,y,26,25,WS_TABSTOP.0|BS_OWNERDRAW as u32))
        }else{
            place(p,spec.id,Some(caption),ctrl,&name)
        };
        if let Some(h)=h{unsafe{let _=SetWindowSubclass(h,Some(warning_proc),96,0);}}
    }
    p.building=None;
}
fn place(p:&mut Panel,id:i32,caption:Option<HWND>,control:HWND,name:&str)->Option<HWND>{
    let edge=p.bounds.iter().find(|b|b.hwnd==control)?.x;
    let c=p.bounds.iter_mut().find(|b|Some(b.hwnd)==caption)?;
    // Keep distinct HWND rectangles even at fractional DPI. The button goes
    // after the caption, never on top of it or the combo's hit target.
    let x=edge-32;let y=c.y;
    c.w=c.w.min(x-c.x-4);
    let (w,h)=(c.w,c.h);let caption=c.hwnd;
    unsafe{let _=SetWindowPos(caption,None,0,0,p.px(w),p.px(h),SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE);}
    Some(p.raw_control("BUTTON",name,id,x-SIDE,y,26,25,WS_TABSTOP.0|BS_OWNERDRAW as u32))
}

// Called after the real controls have been enabled/disabled from the same
// draft. A hidden warning is neither focusable nor clickable.
pub(super) unsafe fn refresh_warnings(p:&Panel,s:&Settings,applied:&Settings){
    if p.visible_page!=Some(p.page as usize)||p.diff_open{return;}
    let own_visible=|h|GetWindowLongW(h,GWL_STYLE) as u32&WS_VISIBLE.0!=0;
    for spec in specs(){
        let Some((ctrl,_,page,label,check))=target(p,spec)else{continue};
        if page!=p.page as usize{continue;}
        let Ok(h)=GetDlgItem(Some(p.hwnd),spec.id)else{continue};
        let shown=own_visible(ctrl);
        let reasons=steps(spec.target,s,applied);
        let blocked=shown&&(GetWindowLongW(ctrl,GWL_STYLE) as u32&WS_DISABLED.0!=0)&&!reasons.is_empty();
        let fallback=spec.help.and_then(|id|GetDlgItem(Some(p.hwnd),id).ok());
        let replace_focus=blocked&&fallback.is_some_and(|help|GetFocus()==help);
        if let Some(help)=fallback{if blocked&&anchored(help){hide();}set_visible(help,shown&&!blocked);}
        if blocked{
            let body=local_steps(&reasons,loc::current());
            let name=format!("{}: {}. {}",loc::tr(WARNING_TITLE),loc::tr(label),body);
            if window_text(h)!=name{
                if anchored(h){hide();}
                let _=SetWindowTextW(h,&HSTRING::from(name));
            }
            // On a disabled full-row switch or colour button, the warning occupies
            // unused ink area only. Raise it when first shown for its own hit target.
            if !own_visible(h)&&(check||action_warning(spec.id)){
                let prev=GetWindow(ctrl,GW_HWNDPREV).unwrap_or_default();
                if prev!=h{
                    let _=SetWindowPos(h,Some(if prev.0.is_null(){HWND_TOP}else{prev}),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
                }
            }
            set_visible(h,true);
            if replace_focus{let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));}
        }else{
            if anchored(h){hide();}
            if GetFocus()==h{
                let next=if shown&&GetWindowLongW(ctrl,GWL_STYLE) as u32&WS_DISABLED.0==0{Some(ctrl)}
                    else if shown{fallback}else{None};
                if let Some(next)=next.or_else(||GetDlgItem(Some(p.hwnd),GROUP_START+page_group(p.page) as i32).ok()){
                    let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(next));
                }
            }
            set_visible(h,false);
        }
    }
}

unsafe fn current_warning_body(owner:HWND,h:HWND)->Option<String>{
    if !IsWindowVisible(h).as_bool(){return None;}
    let spec=spec(GetDlgCtrlID(h))?;
    let valid=PANEL.with(|state|state.try_borrow().ok().is_some_and(|p|p.as_ref().is_some_and(|p|
        p.hwnd==owner && p.visible_page==Some(p.page as usize) && !p.diff_open &&
        target(p,spec).is_some_and(|(ctrl,_,page,_,_)|
            page==p.page as usize && IsWindowVisible(ctrl).as_bool() && GetWindowLongW(ctrl,GWL_STYLE) as u32&WS_DISABLED.0!=0))));
    if !valid{return None;}
    let reasons=steps(spec.target,&draft_values().0,&values().0);
    (!reasons.is_empty()).then(||local_steps(&reasons,loc::current()))
}

// Unlike the always-visible help buttons, these conditional indicators also explain
// themselves on hover. The existing non-activating tracked tooltip is reused.
unsafe extern "system" fn warning_proc(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,_:usize)->LRESULT{
    match msg{
        WM_MOUSEMOVE=>{
            let mut track=TRACKMOUSEEVENT{cbSize:std::mem::size_of::<TRACKMOUSEEVENT>() as u32,dwFlags:TME_LEAVE,hwndTrack:h,..Default::default()};
            let _=TrackMouseEvent(&mut track);
            if !anchored(h){if let Ok(owner)=GetParent(h){if let Some(body)=current_warning_body(owner,h){show_local(owner,h,&body);}}}
        }
        0x02a3=>{if anchored(h){hide();}} // WM_MOUSELEAVE
        WM_SHOWWINDOW if wp.0==0=>{if anchored(h){hide();}}
        WM_NCDESTROY=>{if anchored(h){hide();}let _=RemoveWindowSubclass(h,Some(warning_proc),id);}
        _=>{}
    }
    DefSubclassProc(h,msg,wp,lp)
}

// Keep the UTF-16 tool text alive until the native tooltip is destroyed.
struct Tip{window:HWND,anchor:HWND,_text:HSTRING}
thread_local!{static TIP:RefCell<Option<Tip>>=const{RefCell::new(None)};}
pub(super) unsafe fn hide(){
    let old=TIP.with(|v|v.borrow_mut().take());
    if let Some(t)=old{if IsWindow(Some(t.window)).as_bool(){let _=DestroyWindow(t.window);}}
}
fn anchored(h:HWND)->bool{TIP.with(|v|v.borrow().as_ref().is_some_and(|t|t.anchor==h))}
pub(super) unsafe fn show(owner:HWND,anchor:HWND,body:&str){show_local(owner,anchor,loc::tr(body));}
pub(super) unsafe fn hide_for(anchor:HWND){if anchored(anchor){hide();}}
pub(super) unsafe fn show_row(owner:HWND,anchor:HWND,body:&str,x:i32,y:i32){
    let same=TIP.with(|v|v.borrow().as_ref().is_some_and(|t|t.anchor==anchor && t._text.to_string()==body));
    if !same{show_at(owner,anchor,body,x,y);}
}
unsafe fn show_local(owner:HWND,anchor:HWND,body:&str){
    let mut r=RECT::default();
    if anchor.0.is_null() || !IsWindowVisible(anchor).as_bool() || GetWindowRect(anchor,&mut r).is_err(){return;}
    let gap=(GetDpiForWindow(owner).max(96) as i32*3)/96;
    show_at(owner,anchor,body,r.left,r.bottom+gap);
}
unsafe fn show_at(owner:HWND,anchor:HWND,body:&str,x:i32,y:i32){
    hide();
    if !IsWindowVisible(anchor).as_bool(){return}
    let Ok(tip)=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW,TOOLTIPS_CLASSW,w!(""),
        WINDOW_STYLE(WS_POPUP.0|TTS_NOPREFIX|TTS_ALWAYSTIP),0,0,0,0,Some(owner),None,None,None) else{return};
    let text=HSTRING::from(body);
    let info=TTTOOLINFOW{cbSize:std::mem::size_of::<TTTOOLINFOW>() as u32,uFlags:TTF_TRACK|TTF_IDISHWND|TTF_TRANSPARENT,
        hwnd:owner,uId:anchor.0 as usize,lpszText:PWSTR(text.as_ptr() as *mut u16),..Default::default()};
    let ptr=LPARAM(&info as *const _ as isize);
    if send(tip,TTM_ADDTOOLW,WPARAM(0),ptr).0==0{let _=DestroyWindow(tip);return}
    let dpi=GetDpiForWindow(owner).max(96) as i32;
    send(tip,TTM_SETMAXTIPWIDTH,WPARAM(0),LPARAM((320*dpi/96) as isize));
    let xy=(x as u16 as u32)|((y as u16 as u32)<<16);
    send(tip,TTM_TRACKPOSITION,WPARAM(0),LPARAM(xy as isize));
    send(tip,TTM_TRACKACTIVATE,WPARAM(1),ptr);
    TIP.with(|v|*v.borrow_mut()=Some(Tip{window:tip,anchor,_text:text}));
}
pub(super) unsafe fn command(owner:HWND,id:i32)->bool{
    if warning(id){
        if let Ok(h)=GetDlgItem(Some(owner),id){
            if anchored(h){hide();}
            else if let Some(body)=current_warning_body(owner,h){show_local(owner,h,&body);}
        }
        return true;
    }
    let Some(row)=HELP.iter().find(|r|r.0==id)else{return false};
    if let Ok(h)=GetDlgItem(Some(owner),id){if anchored(h){hide()}else{show(owner,h,row.3)}}
    true
}
pub(super) unsafe fn filter(owner:HWND,msg:&MSG)->bool{
    let same=msg.hwnd==owner||IsChild(owner,msg.hwnd).as_bool();
    if same&&msg.message==WM_KEYDOWN&&msg.wParam.0==13&&is(GetDlgCtrlID(msg.hwnd)){return command(owner,GetDlgCtrlID(msg.hwnd))}
    if !TIP.with(|v|v.borrow().is_some()){return false}
    match msg.message{
        WM_KEYDOWN if msg.wParam.0==27 && same=>{hide();return true}
        WM_KEYDOWN if msg.wParam.0!=32=>hide(),
        WM_LBUTTONDOWN|WM_RBUTTONDOWN|WM_NCLBUTTONDOWN if !anchored(msg.hwnd)=>hide(),
        _=>{}
    }false
}

#[cfg(test)]
pub(super) fn open_for_test(h:HWND)->bool{anchored(h)}

// The page-layout regression asserts every HWND, including conditional warnings
// and the ordinary help buttons they replace. Do not equate selected page
// membership with visibility for these controls.
#[cfg(test)]
pub(super) fn warning_ids_for_test(field:Field)->(i32,Option<i32>){
    let spec=specs().find(|s|s.target==Target::Bound(field)).expect("warning field is registered");
    (spec.id,spec.help)
}
#[cfg(test)]
pub(super) unsafe fn conditional_visibility_for_test(p:&Panel,id:i32,draft:&Settings,applied:&Settings)->Option<bool>{
    let spec=specs().find(|s|s.id==id||s.help==Some(id))?;
    let (control,_,page,_,_)=target(p,spec).expect("registered warning has a target");
    if p.page as usize!=page||p.visible_page!=Some(page)||p.diff_open{return Some(false);}
    let style=GetWindowLongW(control,GWL_STYLE) as u32;
    let shown=style&WS_VISIBLE.0!=0;
    let disabled=style&WS_DISABLED.0!=0;
    let prerequisite=!steps(spec.target,draft,applied).is_empty();
    // Bound fields have no other disable causes. Standalone actions may be
    // disabled for missing track/data too; a real missing prerequisite still
    // has to disable a visible action. The existing independent predicate test
    // proves that steps() agrees with the pre-warning enable rules.
    if matches!(spec.target,Target::Bound(_)) {
        assert_eq!(disabled,prerequisite,"target disable state for warning {}",spec.id);
    }else if shown&&prerequisite{
        assert!(disabled,"visible target with missing prerequisite {}",spec.id);
    }
    let warn=shown&&prerequisite;
    Some(if id==spec.id{warn}else{shown&&!warn})
}

#[cfg(test)]
mod warning_tests{
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

    #[test]
    fn ink_warning_matches_both_prerequisites_and_eight_locales(){
        let mut s=Settings::default();
        for expression in 0..=3{for style in 0..word_effect::STYLES.len() as u32{
            s.expression=expression;s.lyric_style=style;
            let expected=match (expression!=0,style==4){
                (true,true)=>None,(false,true)=>Some(NEED_ACCENTS),(true,false)=>Some(NEED_COLOR),(false,false)=>Some(NEED_BOTH)};
            assert_eq!(ink_requirement(&s),expected);
        }}
        for language in [2,1,3,4,5,6,8,9]{
            let l=|key:&'static str|loc::local(language,key);
            let accents=l(NEED_ACCENTS);let color=l(NEED_COLOR);let both=l(NEED_BOTH);
            assert!(accents.contains(l("Акценты на словах"))&&accents.contains(l("Выключены")),"{language}: {accents}");
            assert!(color.contains(l("Анимация слов"))&&color.contains(l("Только цвет")),"{language}: {color}");
            assert!(both.contains(l("Акценты на словах"))&&both.contains(l("Анимация слов"))&&both.contains(l("Только цвет")),"{language}: {both}");
            for key in [WARNING_TITLE,NEED_ACCENTS,NEED_COLOR,NEED_BOTH]{if language!=2{assert_ne!(l(key),key,"{language}");}}
        }
        // Small icons require perceptible contrast in both palette families.
        let relative=|(r,g,b):Rgb|{let v=|c|{let x=c as f32/255.;if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}};0.2126*v(r)+0.7152*v(g)+0.0722*v(b)};
        for &(theme,_) in appearance::UI_THEMES{
            let p=appearance::palette(theme);let a=relative(p.bg);let b=relative(warning_ink(p.light));
            assert!((a.max(b)+0.05)/(a.min(b)+0.05)>3.,"theme {theme}");
        }
    }

    #[test]
    #[ignore="Creates private synthetic settings windows only; optional screenshots in explicit QA directory"]
    fn native_ink_warnings_follow_controls_and_hover_keyboard_at_four_dpis_eight_languages(){
        unsafe{
            let mut app=SettingsPreview::new().app;
            app.set.expression=2;app.set.lyric_style=3;app.set.ui_theme=1;app.set.lang=2;
            let saved_lang=LANG.swap(2,Ordering::Relaxed);
            let saved_scale=UI_SCALE.with(|v|v.get());
            APPS.with(|apps|{assert!(apps.borrow().is_empty());apps.borrow_mut().push(app);});
            let owner=create_panel(HWND::default()).unwrap();
            struct Cleanup(HWND,u32,f32);
            impl Drop for Cleanup{fn drop(&mut self){unsafe{hide();let _=DestroyWindow(self.0);}APPS.with(|v|v.borrow_mut().clear());LANG.store(self.1,Ordering::Relaxed);UI_SCALE.with(|v|v.set(self.2));}}
            let _clean=Cleanup(owner,saved_lang,saved_scale);
            SetWindowPos(owner,None,-28000,-28000,1504,926,SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
            transition::switch(KARAOKE);
            let rect=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
            let controls=||PANEL.with(|v|{
                let p=v.borrow();let p=p.as_ref().unwrap();
                INK_WARNINGS.map(|(id,field,label)|{
                    let b=p.bindings.iter().find(|b|b.field==field).unwrap();
                    (GetDlgItem(Some(owner),id).unwrap(),b.hwnd,b.caption,label)
                })
            });
            let tip_text=|h|TIP.with(|v|v.borrow().as_ref().filter(|t|t.anchor==h).map(|t|t._text.to_string()));
            let show_state=|h:HWND|GetWindowLongW(h,GWL_STYLE) as u32&WS_VISIBLE.0!=0;
            let save_frame=|name:&str|{
                let Some(dir)=std::env::var_os("WAVEBAR_QA_INK_WARNING_DIR") else{return;};
                let dir=std::path::PathBuf::from(dir);assert!(dir.is_dir());
                transition::repaint(owner);let mut rc=RECT::default();GetClientRect(owner,&mut rc).unwrap();
                let frame=Surface::new(rc.right,rc.bottom).unwrap();
                #[link(name="user32")]extern "system"{fn PrintWindow(hwnd:HWND,dc:HDC,flags:u32)->i32;}
                assert_ne!(PrintWindow(owner,frame.dc,3),0);let _=GdiFlush();
                let mut b=Buf::new(rc.right,rc.bottom,0);for(i,v)in b.px.iter_mut().enumerate(){*v=*frame.bits.add(i)|0xff000000;}
                crate::app_tests::save(dir.join(format!("{name}.bmp")),&b);
            };
            for lang in [2,1,3,4,5,6,8,9]{for scale in [1.0f32,1.25,1.5,2.0]{
                LANG.store(lang,Ordering::Relaxed);APPS.with(|a|a.borrow_mut()[0].set.lang=lang);
                PANEL.with(|v|v.borrow_mut().as_mut().unwrap().scale=scale);UI_SCALE.with(|v|v.set(scale));
                rebuild();stage(Field::Expression,2);stage(Field::LyricStyle,3);refresh();
                let rows=controls();let before=rows.map(|(_,combo,_,_)|rect(combo));
                for (h,combo,caption,label) in rows{
                    assert!(show_state(h)&&IsWindowVisible(h).as_bool());assert!(!IsWindowEnabled(combo).as_bool());
                    assert_eq!(GetWindowLongW(h,GWL_STYLE) as u32&WS_TABSTOP.0,WS_TABSTOP.0);
                    let (a,b,c)=(rect(caption),rect(h),rect(combo));
                    assert!(a.right<=b.left && b.right<=c.left && b.top>=c.top && b.bottom<=c.bottom,"{lang}/{scale}: {a:?} {b:?} {c:?}");
                    let font=HFONT(send(caption,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
                    assert!(mask_text_width(font,loc::tr(label))<=a.right-a.left,"label clipped {lang}/{scale} {label}");
                    assert!(window_text(h).contains(loc::tr(NEED_COLOR))&&window_text(h).contains(loc::tr(label)));
                    let draft=draft_values().0;
                    send(h,WM_MOUSEMOVE,WPARAM(0),LPARAM(0x000b000b));assert_eq!(tip_text(h).as_deref(),Some(loc::tr(NEED_COLOR)));
                    send(h,0x02a3,WPARAM(0),LPARAM(0));assert!(!anchored(h));
                    let key=|v|MSG{hwnd:h,message:WM_KEYDOWN,wParam:WPARAM(v),..Default::default()};
                    assert!(filter(owner,&key(13)));assert_eq!(tip_text(h).as_deref(),Some(loc::tr(NEED_COLOR)));
                    assert!(filter(owner,&key(27)));assert!(!anchored(h));assert!(draft_values().0==draft);
                }
                if lang==2&&scale==1.{save_frame("karaoke-warning-disabled");}
                // Enabling the actual animation hides the warning and any open
                // tooltip, without moving or resetting either dropdown.
                let (h,_,_,_)=rows[0];assert!(command(owner,GetDlgCtrlID(h)));assert!(anchored(h));
                stage(Field::LyricStyle,4);refresh();
                assert!(!anchored(h));
                for (i,(h,combo,_,_)) in rows.into_iter().enumerate(){assert!(!show_state(h)&&IsWindowEnabled(combo).as_bool());assert_eq!(rect(combo),before[i]);}
                if lang==2&&scale==1.{save_frame("karaoke-warning-enabled");}
                stage(Field::Expression,0);refresh();
                for (h,combo,_,_) in rows{assert!(show_state(h)&&!IsWindowEnabled(combo).as_bool());assert!(window_text(h).contains(loc::tr(NEED_ACCENTS)));}
                stage(Field::LyricStyle,3);refresh();
                for (h,combo,_,_) in rows{assert!(show_state(h)&&!IsWindowEnabled(combo).as_bool());assert!(window_text(h).contains(loc::tr(NEED_BOTH)));}
                stage(Field::Expression,2);refresh();
                // Help must vanish on navigation and return only if the real
                // dependency is still disabled.
                assert!(command(owner,INK_CONTRAST));assert!(anchored(rows[1].0));
                transition::switch(WORDS);assert!(!anchored(rows[1].0));assert!(rows.iter().all(|(h,_,_,_)|!show_state(*h)));
                transition::switch(KARAOKE);assert!(rows.iter().all(|(h,combo,_,_)|show_state(*h)&&!IsWindowEnabled(*combo).as_bool()));
            }}
        }
    }
}
#[cfg(test)]
mod dependent_warning_tests{
    use super::*;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

    // This is the original enablement rule, kept only in the regression test.
    fn old(f:Field,s:&Settings)->bool{
        use Field::*;
        match f{
            ManualWidth=>!s.auto_width,
            TranslateMode|TranslationPack|Tolerance=>!s.local_only,
            TranslateTarget|TranslateOnline=>s.translation.mode!=0&&!s.local_only,
            TranslateSource(i)=>s.translation.mode==2&&!s.local_only&&i!=lyrics::translate::target_for_app(s.translation.target,s.lang) as usize,
            BgSpeed|Density|BgSize|Brightness=>s.ambient!=0||holidays::active(s.holiday)!=0,
            BgColor=>s.ambient!=0&&s.ambient!=8&&holidays::active(s.holiday)==0,
            Orbits=>s.cover&&s.cover_fx==1,
            CoverSpeed=>s.cover&&s.cover_fx!=0,
            Mirror|Ring|CoverFx=>s.cover,
            PauseDuration=>s.pause_slide,
            IdleDuration=>!matches!(s.idle_behavior,1|2),
            LyricStyle=>s.expression!=0,
            InkMode|InkStrength=>s.expression!=0&&s.lyric_style==4,
            TextGlowMode|TextGlowIntensity=>s.text_glow,
            NextLabel=>s.queue_mode!=0,
            _=>true,
        }
    }

    #[test]
    fn all_dependent_rules_preserve_enablement_and_localized_prerequisites(){
        let mut s=Settings::default();
        let check=|s:&Settings|{
            for spec in specs(){if let Target::Bound(f)=spec.target{
                assert_eq!(field_enabled(f,s),old(f,s),"{f:?}");
                for lang in [2,1,3,4,5,6,8,9]{
                    let reason=local_steps(&field_steps(f,s),lang);
                    assert_eq!(reason.is_empty(),old(f,s));
                    assert!(!reason.contains("{0}")&&!reason.contains("{1}"));
                }
            }}
        };
        use Field::*;
        for mode in 0..=2{for local in [true,false]{for &target in lyrics::translate::TARGET_IDS{for lang in [2,1,3,4,5,6,8,9]{
            s.translation.mode=mode;s.local_only=local;s.translation.target=target;s.lang=lang;check(&s);
        }}}}
        for cover in [false,true]{for fx in 0..=6{s.cover=cover;s.cover_fx=fx;check(&s);}}
        for effect in 0..=10{for holiday in 0..=5{s.ambient=effect;s.holiday=holiday;check(&s);}}
        for expression in 0..=3{for style in 0..word_effect::STYLES.len() as u32{s.expression=expression;s.lyric_style=style;check(&s);}}
        for auto in [true,false]{for glow in [true,false]{for pause in [true,false]{
            s.auto_width=auto;s.text_glow=glow;s.pause_slide=pause;
            for idle in 0..=4{for queue in 0..=2{s.idle_behavior=idle;s.queue_mode=queue;check(&s);}}
        }}}
        s.local_only=true;s.translation.mode=0;s.translation.target=0;
        assert_eq!(field_steps(TranslateSource(0),&s),[Step::Sentence(LOCAL_TEXTS),Step::Choose("Переводить","Выбранные языки"),Step::Sentence(OTHER_TARGET)]);
        s.cover=false;s.cover_fx=0;
        assert_eq!(field_steps(Orbits,&s),[Step::Except("Форма","Выкл."),Step::Choose("Эффект обложки","Орбиты")]);
        s.holiday=2;s.ambient=8;
        assert_eq!(field_steps(BgColor,&s),[Step::Choose("Праздничная тема","Выключена"),Step::Sentence(AMBIENT_COLOR)]);
        let mut applied=s;applied.obs=false;s.obs=false;
        assert_eq!(steps(Target::Control(OBS_COPY),&s,&applied),[Step::Enable("Выводить виджет в OBS"),Step::Sentence(APPLY)]);
        s.obs=true;assert_eq!(steps(Target::Control(OBS_COPY),&s,&applied),[Step::Sentence(APPLY)]);
        applied.obs=true;assert!(steps(Target::Control(OBS_COPY),&s,&applied).is_empty());
        for lang in [2,1,3,4,5,6,8,9]{
            let l=|v:&'static str|loc::local(lang,v);
            let tests:&[(&str,&[&str])]=&[
                (LOCAL_TEXTS,&["Тексты песен","Только локальные тексты"]),
                (AMBIENT_EFFECT,&["Фоновый эффект","Праздничная тема"]),
                (AMBIENT_COLOR,&["Фоновый эффект","Выключен","Снег"]),
                (OTHER_TARGET,&["На какой язык"]),
                (IDLE_ANIMATION,&["Когда музыки нет","Мягкое исчезновение","Сдвиг с размытием","Уменьшение"]),
                (APPLY,&["Применить всё"]),
            ];
            for &(key,labels) in tests{
                let body=loc::local(lang,key);
                for label in labels{assert!(body.contains(loc::local(lang,label)),"{lang}: {body} missing {}",loc::local(lang,label));}
                if lang!=2{assert_ne!(body,key);}
            }
            for step in [Step::Enable("Свечение текста"),Step::Disable("По длине текста"),Step::Choose("Эффект обложки","Орбиты"),Step::Except("Доступ к очереди","Выключен")]{
                let text=step.localized(lang);assert!(!text.contains('{'));
                match step{
                    Step::Enable(a)|Step::Disable(a)=>assert!(text.contains(l(a))),
                    Step::Choose(a,b)|Step::Except(a,b)=>assert!(text.contains(l(a))&&text.contains(l(b))),
                    _=>unreachable!(),
                }
            }
        }
        let ids=specs().map(|x|x.id).collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(),37);assert!(ids.into_iter().all(warning));
    }

    #[test]
    #[ignore="Creates only private synthetic HWND fixtures; no live application or playback"]
    fn native_dependent_warnings_match_actual_controls_at_four_dpis_eight_languages(){
        unsafe{
            let mut app=SettingsPreview::new().app;
            app.set.ui_theme=1;app.set.lang=2;
            let saved_lang=LANG.swap(2,Ordering::Relaxed);
            let saved_scale=UI_SCALE.with(|v|v.get());
            let mut off=app.set;
            off.auto_width=true;off.local_only=true;off.translation.mode=0;off.translation.target=0;
            off.ambient=0;off.holiday=1;off.cover=false;off.cover_fx=0;off.pause_slide=false;off.idle_behavior=1;
            off.expression=0;off.lyric_style=4;off.ink_mode=4;off.text_glow=false;off.queue_mode=0;off.obs=false;
            let mut on=off;
            on.auto_width=false;on.local_only=false;on.translation.mode=2;on.translation.target=1;
            on.ambient=5;on.cover=true;on.cover_fx=1;on.pause_slide=true;on.idle_behavior=0;on.expression=2;on.text_glow=true;on.queue_mode=1;on.obs=true;
            app.set=off;
            APPS.with(|v|{assert!(v.borrow().is_empty());v.borrow_mut().push(app);});
            let owner=create_panel(HWND::default()).unwrap();
            // The test desktop uses the physical monitor's 1460px work-area
            // cap. Allow the synthetic owner to represent a 3008x1852 canvas;
            // this subclass exists only in this test, never in the app.
            unsafe extern "system" fn fixture_size(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT{
                let result=DefSubclassProc(h,msg,wp,lp);
                if msg==WM_GETMINMAXINFO&&lp.0!=0{
                    let m=&mut *(lp.0 as *mut MINMAXINFO);
                    m.ptMaxSize=POINT{x:5000,y:5000};
                    m.ptMaxTrackSize=POINT{x:5000,y:5000};
                }
                result
            }
            assert!(SetWindowSubclass(owner,Some(fixture_size),98,0).as_bool());
            struct Cleanup(HWND,u32,f32);
            impl Drop for Cleanup {fn drop(&mut self){unsafe{hide();let _=DestroyWindow(self.0);}APPS.with(|v|v.borrow_mut().clear());LANG.store(self.1,Ordering::Relaxed);UI_SCALE.with(|v|v.set(self.2));}}
            let _clean=Cleanup(owner,saved_lang,saved_scale);
            SetWindowPos(owner,None,-28000,-28000,1504,926,SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
            let rect=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
            let shown=|h|GetWindowLongW(h,GWL_STYLE) as u32&WS_VISIBLE.0!=0;
            let set=|s:Settings|{APPS.with(|v|v.borrow_mut()[0].set=s);refresh();};
            let pages=[0,WORDS,TRANSLATION,MODELS_PAGE,4,5,TRANSITIONS,KARAOKE,SOURCE_PAGE];
            let save_frame=|name:&str|{
                let Some(dir)=std::env::var_os("WAVEBAR_QA_INK_WARNING_DIR")else{return};
                let dir=std::path::PathBuf::from(dir);assert!(dir.is_dir());
                transition::repaint(owner);let mut rc=RECT::default();GetClientRect(owner,&mut rc).unwrap();
                let frame=Surface::new(rc.right,rc.bottom).unwrap();
                #[link(name="user32")]extern "system"{fn PrintWindow(hwnd:HWND,dc:HDC,flags:u32)->i32;}
                assert_ne!(PrintWindow(owner,frame.dc,3),0);let _=GdiFlush();
                let mut b=Buf::new(rc.right,rc.bottom,0);for(i,v)in b.px.iter_mut().enumerate(){*v=*frame.bits.add(i)|0xff000000;}
                crate::app_tests::save(dir.join(format!("{name}.bmp")),&b);
            };
            let mut count=0usize;
            for lang in [2,1,3,4,5,6,8,9]{for scale in [1.0f32,1.25,1.5,2.0]{
                off.lang=lang;on.lang=lang;LANG.store(lang,Ordering::Relaxed);set(off);
                let (w,h)=((1504.*scale).round() as i32,(926.*scale).round() as i32);
                SetWindowPos(owner,None,-28000,-28000,w,h,SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOSENDCHANGING).unwrap();
                let mut client=RECT::default();GetClientRect(owner,&mut client).unwrap();
                assert_eq!((client.right,client.bottom),(w,h),"private fixture needs exact DPI canvas");
                PANEL.with(|v|{let mut p=v.borrow_mut();let p=p.as_mut().unwrap();p.scale=scale;p.inset=0;p.extra_y=0;});UI_SCALE.with(|v|v.set(scale));rebuild();
                let all=PANEL.with(|v|{
                    let p=v.borrow();let p=p.as_ref().unwrap();
                    specs().map(|sp|{
                        let (ctrl,cap,page,label,check)=target(p,sp).expect("all dependency targets exist");
                        let h=GetDlgItem(Some(owner),sp.id).expect("all warnings exist");
                        (sp,ctrl,cap,page,label.to_owned(),check,h,rect(ctrl))
                    }).collect::<Vec<_>>()
                });
                assert_eq!(all.len(),37);
                for page in pages{
                    set(off);transition::switch(page);
                    for state in [off,on]{
                        set(state);
                        for (sp,ctrl,cap,p,label,check,h,original) in &all{
                            if *p!=page as usize{assert!(!shown(*h));continue;}
                            assert_eq!(rect(*ctrl),*original,"control moved: {label} {lang}/{scale}");
                            let expected=shown(*ctrl)&&!IsWindowEnabled(*ctrl).as_bool()&&!steps(sp.target,&state,&state).is_empty();
                            assert_eq!(shown(*h),expected,"{lang}/{scale} {label} {:?} expected {expected}",sp.target);
                            if let Some(id)=sp.help{
                                let help=GetDlgItem(Some(owner),id).unwrap();
                                assert_eq!(shown(help),shown(*ctrl)&&!expected,"help {label}");
                            }
                            if !expected{continue;}
                            count+=1;
                            assert_eq!(GetWindowLongW(*h,GWL_STYLE) as u32&WS_TABSTOP.0,WS_TABSTOP.0);
                            assert!(IsWindowVisible(*h).as_bool()&&IsWindowEnabled(*h).as_bool());
                            let body=local_steps(&steps(sp.target,&state,&state),lang);
                            assert!(window_text(*h).contains(&body)&&window_text(*h).contains(loc::tr(label)));
                            let b=rect(*h);let c=rect(*ctrl);
                            if !cap.0.is_null()&&!*check{
                                let a=rect(*cap);
                                assert!(a.right<=b.left&&b.right<=c.left&&b.top>=c.top&&b.bottom<=c.bottom,"{label} {a:?} {b:?} {c:?}");
                                let font=HFONT(send(*cap,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
                                assert!(mask_text_width(font,loc::tr(label))<=a.right-a.left,"caption clipped {label} {lang}/{scale}");
                            }
                            if *check||action_warning(sp.id){
                                assert!(b.left>=c.left&&b.right<=c.right&&b.top>=c.top&&b.bottom<=c.bottom);
                                let mut point=POINT{x:(b.left+b.right)/2,y:(b.top+b.bottom)/2};
                                assert!(ScreenToClient(owner,&mut point).as_bool());
                                let mut client=RECT::default();GetClientRect(owner,&mut client).unwrap();
                                assert!(inside(point,client),"fixture client does not contain warning: {lang}/{scale} {label}: {point:?} {client:?}");
                                assert_eq!(ChildWindowFromPointEx(owner,point,CWP_SKIPINVISIBLE|CWP_SKIPDISABLED),*h,"warning hit target {lang}/{scale}: {label} {point:?} {client:?}");
                                let font=HFONT(send(*ctrl,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
                                let space=c.right-c.left-(if *check{88.0}else{41.0}*scale).round() as i32;
                                assert!(mask_text_width(font, &window_text(*ctrl))<=space,"row clipped {label} {lang}/{scale}");
                            }
                            let before=draft_values().0;
                            send(*h,WM_MOUSEMOVE,WPARAM(0),LPARAM(0x000b000b));
                            assert_eq!(TIP.with(|v|v.borrow().as_ref().filter(|t|t.anchor==*h).map(|t|t._text.to_string())),Some(body.clone()));
                            send(*h,0x02a3,WPARAM(0),LPARAM(0));assert!(!anchored(*h));
                            let key=|v|MSG{hwnd:*h,message:WM_KEYDOWN,wParam:WPARAM(v),..Default::default()};
                            assert!(filter(owner,&key(13)));
                            assert_eq!(TIP.with(|v|v.borrow().as_ref().filter(|t|t.anchor==*h).map(|t|t._text.to_string())),Some(body));
                            assert!(filter(owner,&key(27)));assert!(!anchored(*h));assert!(draft_values().0==before);
                        }
                        if lang==2&&scale==1.0{save_frame(&format!("page-{page}-{}",if state==off{"disabled"}else{"enabled"}));}
                    }
                }
            }}
            eprintln!("checked {count} visible disabled indicators across 8 languages × 4 DPI");
            assert!(count>=1000);
            // Hidden width stays hidden by default. A pending manual edit keeps
            // that existing row visible and genuinely disabled; help swaps only then.
            set(on);transition::switch(0);stage(Field::ManualWidth,0);stage(Field::AutoWidth,1);refresh();
            let sp=specs().find(|sp|sp.target==Target::Bound(Field::ManualWidth)).unwrap();
            let h=GetDlgItem(Some(owner),sp.id).unwrap();
            assert!(shown(h));stage(Field::AutoWidth,0);refresh();assert!(!shown(h));
        }
    }
}

#[cfg(test)]
mod word_search_ui_tests{
    use super::*;
    #[test]
    #[ignore="Uses disposable native settings, synthetic edition records and private desktop/hive only"]
    fn word_search_help_and_edition_credits_native(){
        unsafe {
            assert!(std::env::var_os("WAVEBAR_QA_HIVE_DIR").is_some());
            let mut app=SettingsPreview::new().app;
            app.set.lang=2;app.set.local_only=false;app.set.ui_theme=1;
            let old_lang=LANG.swap(2,Ordering::Relaxed);let old_scale=UI_SCALE.with(|v|v.get());
            APPS.with(|v|{assert!(v.borrow().is_empty());v.borrow_mut().push(app);});
            let owner=create_panel(HWND::default()).unwrap();
            let original=LAST_SNAPSHOT.with(|v|{let old=v.borrow().clone();let mut s=v.borrow_mut();
                s.has_session=true;s.title="QA Editions".into();s.artist="QA Artist".into();s.album="Северный сад".into();s.dur_ms=180000;old});
            struct Cleanup(HWND,u32,f32,Snapshot);
            impl Drop for Cleanup {fn drop(&mut self){unsafe{hide();let _=DestroyWindow(self.0);}
                lyrics::variants::stop();APPS.with(|v|v.borrow_mut().clear());LAST_SNAPSHOT.with(|v|*v.borrow_mut()=self.3.clone());
                LANG.store(self.1,Ordering::Relaxed);UI_SCALE.with(|v|v.set(self.2));}}
            let _clean=Cleanup(owner,old_lang,old_scale,original);
            // Simulate each logical scale on a correspondingly sized canvas, not controls
            // outside a fixed 1504px test client. No system display settings are changed.
            unsafe extern "system" fn fixture_size(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_:usize,_:usize)->LRESULT{
                let result=DefSubclassProc(h,msg,wp,lp);
                if msg==WM_GETMINMAXINFO&&lp.0!=0 {let m=&mut *(lp.0 as *mut MINMAXINFO);
                    m.ptMaxSize=POINT{x:5000,y:5000};m.ptMaxTrackSize=POINT{x:5000,y:5000};}
                result
            }
            assert!(SetWindowSubclass(owner,Some(fixture_size),108,0).as_bool());
            let pump=|ms:u64|{let end=Instant::now()+Duration::from_millis(ms);
                while Instant::now()<end{let mut msg=MSG::default();for _ in 0..150{
                    if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}let _=TranslateMessage(&msg);DispatchMessageW(&msg);}
                    std::thread::sleep(Duration::from_millis(2));}};
            let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
            let rect=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
            let get=|id|GetDlgItem(Some(owner),id).unwrap();
            let tip=|h|TIP.with(|v|v.borrow().as_ref().filter(|t|t.anchor==h).map(|t|t._text.to_string()));
            let field=|f:Field|PANEL.with(|v|{let s=v.borrow();let b=s.as_ref().unwrap().bindings.iter().find(|b|b.field==f).unwrap();(b.caption,b.hwnd)});
            let cmd=|id|send(owner,WM_COMMAND,WPARAM(id as usize),LPARAM(get(id).0 as isize));
            let save=|name:&str,h:HWND,popup:bool|{
                let Some(dir)=std::env::var_os("WAVEBAR_QA_WORD_SEARCH_FRAMES") else{return};
                let mut rc=RECT::default();GetClientRect(h,&mut rc).unwrap();let frame=Surface::new(rc.right,rc.bottom).unwrap();
                #[link(name="user32")]extern "system"{fn PrintWindow(hwnd:HWND,dc:HDC,flags:u32)->i32;}
                if popup{send(h,WM_PRINTCLIENT,WPARAM(frame.dc.0 as usize),LPARAM(0));}
                else{let _=windows::Win32::Graphics::Gdi::UpdateWindow(h);
                    assert_ne!(PrintWindow(h,frame.dc,if name=="help-RU"||name=="edition-details-RU"{0}else{3}),0);}
                let _=GdiFlush();let mut b=Buf::new(rc.right,rc.bottom,0);
                for (i,p) in b.px.iter_mut().enumerate(){*p=*frame.bits.add(i)|0xff000000;}
                crate::app_tests::save(std::path::PathBuf::from(dir).join(format!("{name}.bmp")),&b);
            };
            for lang in [2,1,3,4,5,6,8,9]{for scale in [1.0f32,1.25,1.5,2.0]{
                LANG.store(lang,Ordering::Relaxed);APPS.with(|v|v.borrow_mut()[0].set.lang=lang);
                PANEL.with(|v|{let mut p=v.borrow_mut();let p=p.as_mut().unwrap();p.scale=scale;p.inset=0;p.extra_y=0;});
                SetWindowPos(owner,None,0,0,(1504.*scale).round() as i32,(926.*scale).round() as i32,
                    SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOSENDCHANGING).unwrap();
                UI_SCALE.with(|v|v.set(scale));rebuild();
                let t=crate::requested_track().unwrap();assert!(t.precise);
                lyrics::variants::seed_ui_fixture(&t);
                // Open the same search tab as the user, populate its production menu, and open the real combo.
                cmd(100+WORDS as i32);
                let end=Instant::now()+Duration::from_secs(2);
                while Instant::now()<end && !PANEL.with(|p|p.borrow().as_ref().is_some_and(|p|p.page==WORDS && p.visible_page==Some(WORDS as usize))){
                    let mut msg=MSG::default();
                    for _ in 0..100 {if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}let _=TranslateMessage(&msg);DispatchMessageW(&msg);}
                    std::thread::sleep(Duration::from_millis(2));
                }
                refresh();assert!(PANEL.with(|p|p.borrow().as_ref().is_some_and(|p|p.page==WORDS && p.visible_page==Some(WORDS as usize))),"Words tab did not activate");

                let combo=get(VERSIONS);let field_rect=rect(combo);let win=rect(owner);
                // Keep the tested control in the visible work area of the private desktop, even for simulated 200% sizing.
                SetWindowPos(owner,None,win.left+350-field_rect.left,win.top+308-field_rect.top,0,0,
                    SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOSENDCHANGING).unwrap();
                for (id,f,key) in [(TIMING_PRIORITY,Field::LyricTiming,TIMING_HELP),(LINE_TOLERANCE,Field::Tolerance,TOLERANCE_HELP)]{
                    let h=get(id);let (caption,control)=field(f);let (a,b,c)=(rect(caption),rect(h),rect(control));
                    assert!(IsWindowVisible(h).as_bool()&&GetWindowLongW(h,GWL_STYLE) as u32 & WS_TABSTOP.0!=0,"{lang}/{scale} id {id} style {:x} parent {} control {}",GetWindowLongW(h,GWL_STYLE),IsWindowVisible(owner).as_bool(),IsWindowVisible(control).as_bool());
                    assert!(a.right<=b.left && b.right<=c.left && b.top>=c.top && b.bottom<=c.bottom,"{lang}/{scale}: {a:?} {b:?} {c:?}");
                    let mut point=POINT{x:(b.left+b.right)/2,y:(b.top+b.bottom)/2};let _=ScreenToClient(owner,&mut point);
                    assert_eq!(ChildWindowFromPointEx(owner,point,CWP_SKIPINVISIBLE|CWP_SKIPDISABLED),h,"{lang}/{scale} id {id} hit {point:?}: {b:?}");
                    let before=draft_values().0;send(h,BM_CLICK,WPARAM(0),LPARAM(0));assert_eq!(tip(h).as_deref(),Some(loc::tr(key)));
                    if lang==2&&scale==1.0&&id==TIMING_PRIORITY{
                        pump(360);transition::repaint(owner);save("settings-RU",owner,false);
                        let origin=rect(owner);let album=rect(field(Field::LyricTiming).0);let choice=rect(field(Field::LyricTiming).1);
                        let end=rect(get(FIND_VERSIONS));println!("CROP {:?}",
                            (album.left-origin.left-8,album.top-origin.top-66,choice.right-origin.left+8,end.bottom-origin.top+39));
                        if let Some(t)=TIP.with(|v|v.borrow().as_ref().map(|t|t.window)){save("help-RU",t,false);}
                    }
                    let key_msg=|v|MSG{hwnd:h,message:WM_KEYDOWN,wParam:WPARAM(v),..Default::default()};
                    assert!(filter(owner,&key_msg(27)));assert!(filter(owner,&key_msg(13)));
                    assert_eq!(tip(h).as_deref(),Some(loc::tr(key)));assert!(filter(owner,&key_msg(27)));
                    assert!(draft_values().0==before && !anchored(h));
                }
                let count=send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0;assert_eq!(count,15,"{lang}/{scale} rows");
                let first=combo_text(combo,1);
                assert!(lyrics::variants::compact_caption(&first).starts_with("Алёна Мирская · 50% · "));
                assert!(lyrics::variants::full_caption(&first).unwrap().contains("#500001"));
                assert!(lyrics::variants::full_caption(&first).unwrap().contains("50%"));
                assert!(lyrics::variants::full_caption(&first).unwrap().contains("Северный сад"));
                let second=combo_text(combo,2);
                assert!(lyrics::variants::compact_caption(&second).starts_with("Кай Лин ("));
                assert!(lyrics::variants::full_caption(&second).unwrap().contains(loc::tr("Разметка")));
                for i in 1..15{assert_eq!(send(combo,CB_GETITEMDATA,WPARAM(i),LPARAM(0)).0,500000+i as isize);}
                assert!(!lyrics::variants::compact_caption(&first).contains(" │ "));
                if lang==2{assert_eq!(lyrics::variants::compact_caption(&first),"Алёна Мирская · 50% · старт 4 с");}
                assert!(combo_text(combo,2).contains(loc::tr("Автор не указан")));
                let unknown=combo_text(combo,3);
                assert!(lyrics::variants::full_caption(&unknown).unwrap().contains(loc::tr("Альбом")));
                assert!(lyrics::variants::compact_caption(&unknown).starts_with(loc::tr("Автор не указан")));
                for i in 1..15 {
                    let item=combo_text(combo,i);
                    let short=lyrics::variants::compact_caption(&item);
                    assert!(!short.contains(&format!("#{}",500000+i))&&!short.contains("Северный сад"));
                }
                if lang!=2{for k in [TIMING_HELP,TOLERANCE_HELP,"Автор текста","Разметка","Автор не указан"]{assert_ne!(loc::tr(k),k);}}
                let mut ci=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
                GetComboBoxInfo(combo,&mut ci).unwrap();let list=ci.hwndList;let closed=rect(combo);
                if lang==2{
                    send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
                    list_scroll::settle_native_popup_opening(list);let fly=rect(list);let owner_rect=rect(owner);
                    assert!(fly.left>=owner_rect.left && fly.right<=owner_rect.right && fly.right-fly.left>=closed.right-closed.left);
                    assert!(fly.right-fly.left<=(420.*scale).round() as i32,"compact popup too wide: {fly:?}");
                    assert_eq!(rect(combo),closed);
                    let mut mi=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
                    assert!(GetMonitorInfoW(MonitorFromWindow(combo,MONITOR_DEFAULTTONEAREST),&mut mi).as_bool());
                    assert!(fly.left>=mi.rcWork.left && fly.right<=mi.rcWork.right);
                    let mut row=RECT::default();assert_eq!(send(list,LB_GETITEMRECT,WPARAM(1),LPARAM(&mut row as *mut _ as isize)).0,0);
                    let hit=LPARAM((((row.top+row.bottom)/2)<<16 | (row.right-3)) as isize);
                    assert_eq!(send(list,LB_ITEMFROMPOINT,WPARAM(0),hit).0,1);
                    if scale==1.0{save("editions-RU",list,true);}
                    // A short row must still reveal identity, provenance, percentage
                    // meaning and the first word timestamp, even when it fits.
                    send(list,WM_MOUSEMOVE,WPARAM(0),hit);send(list,0x02a1,WPARAM(0),hit);
                    assert_eq!(tip(list).as_deref(),lyrics::variants::full_caption(&first),"short row details");
                    if lang==2&&scale==1.0{
                        let tip_window=TIP.with(|v|v.borrow().as_ref().map(|t|t.window)).unwrap();
                        save("edition-details-RU",tip_window,false);
                    }
                    send(list,0x02a3,WPARAM(0),LPARAM(0));assert!(tip(list).is_none());

                    send(list,LB_SETTOPINDEX,WPARAM(5),LPARAM(0));assert!(send(list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0>=4);
                    send(list,LB_SETTOPINDEX,WPARAM(5),LPARAM(0));send(list,LB_GETITEMRECT,WPARAM(6),LPARAM(&mut row as *mut _ as isize));
                    let hit=LPARAM((((row.top+row.bottom)/2)<<16 | 30) as isize);
                    send(list,WM_MOUSEMOVE,WPARAM(0),hit);send(list,0x02a1,WPARAM(0),hit);
                    assert_eq!(tip(list).as_deref(),lyrics::variants::full_caption(&combo_text(combo,6)),"long credit tooltip {scale}");
                    send(list,0x02a3,WPARAM(0),LPARAM(0));assert!(tip(list).is_none());
                    send(combo,WM_KEYDOWN,WPARAM(0x28),LPARAM(0)); // browse only
                    assert_eq!(lyrics::variants::selected(&t),0);
                    send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
                    assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
                    assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,0);
                }
            }}
            println!("8 languages × 4 scales, both native help controls; 4 popup sizes, geometry, credits, keyboard, hit test and scroll.");
        }
    }
}
