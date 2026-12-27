//! Modal WaveBar notices. Use actual child buttons for focus, keyboard and accessibility.
use super::*;
pub(crate) mod anchor;
use windows::Win32::UI::Input::KeyboardAndMouse::{IsWindowEnabled, SetActiveWindow, SetFocus};
thread_local! {static ACTIVE:RefCell<Option<Dialog>>=const{RefCell::new(None)};}
#[cfg(test)]
thread_local! {
    static BROWSER_QA_SCALE:std::cell::Cell<Option<f32>>=const{std::cell::Cell::new(None)};
    static BROWSER_QA_OK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}

struct Dialog {
    title: String,
    body: String,
    scale: f32,
    theme: u32,
    compact: bool,
    answer: Option<usize>,
    primary: usize,
    warning: bool,
    warning_height:i32,
    obs_alert:Option<String>,
    obs_alert_px:i32,
    rows:usize,
    exit_request:Option<anchor::ExitRequest>,
}
impl Dialog {
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    unsafe fn draw(&self, dc: HDC, r: RECT) {
        let p = appearance::palette(self.theme);
        let x = |n| self.px(n);
        fill(dc, r, p.surface);
        if !self.compact {
            for y in 0..r.bottom {
                let t = 1. - y as f32 / r.bottom as f32;
                fill(
                    dc,
                    RECT {
                        top: y,
                        bottom: y + 1,
                        ..r
                    },
                    mix(p.surface, p.accent, 0.08 * t * t),
                );
            }
        }
        let title=RECT{left:x(43),top:x(18),right:r.right-x(43),bottom:x(51)};
        design::styled(dc,&self.title,title,p.text,DT_CENTER|DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS,x(19),600);
        let mut body=RECT{left:x(22),right:r.right-x(22),top:x(62),bottom:r.bottom-x(70)};
        let flags=DT_CENTER|DT_WORDBREAK|DT_NOPREFIX;
        if self.warning {
            let warning=loc::tr(crate::web_music::CONSENT);
            let area=RECT{bottom:body.top+x(self.warning_height),..body};
            body.bottom=r.bottom-x(14+50*self.rows as i32);
            let red=if p.light {(174,31,53)}else{(255,151,154)};
            design::styled(dc,warning,area,red,flags,x(15),600);
            body.top=area.bottom;
        }
        if let Some(alert)=self.obs_alert.as_deref() {
            let alert_area=RECT{bottom:body.top+self.obs_alert_px,..body};
            let red=if p.light {(174,31,53)}else{(255,151,154)};
            design::styled(dc,alert,alert_area,red,flags,x(15),600);
            body.top=alert_area.bottom+x(4);
        }
        design::styled(dc,&self.body,body,p.muted,flags,x(15),400);
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| {
        match msg {
            WM_PRINTCLIENT => {
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                ACTIVE.with(|v| {
                    if let Some(d) = v.borrow().as_ref() {
                        d.draw(HDC(wp.0 as *mut _), r)
                    }
                });
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                ACTIVE.with(|v| {
                    if let Some(d) = v.borrow().as_ref() {
                        d.draw(dc, r)
                    }
                });
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DRAWITEM if lp.0 != 0 => {
                let item = &*(lp.0 as *const DrawItem);
                paint_button_frame(item, |item| {
                let saved = SaveDC(item.dc);

                ACTIVE.with(|v| {
                    let state = v.borrow();
                    let Some(d) = state.as_ref() else { return };
                    let p = appearance::palette(d.theme);
                    let x = |n| d.px(n);
                    let r = item.rect;
                    fill(item.dc, r, p.surface);
                    if item.control_id == 99 {
                        if !d.compact {
                            let mut bounds = RECT::default();
                            let _ = GetClientRect(hwnd, &mut bounds);
                            for y in 0..r.bottom {
                                let f = 1. - (x(10) + y) as f32 / bounds.bottom.max(1) as f32;
                                fill(
                                    item.dc,
                                    RECT {
                                        top: y,
                                        bottom: y + 1,
                                        ..r
                                    },
                                    mix(p.surface, p.accent, 0.08 * f * f),
                                );
                            }
                        }
                        design::icon(item.dc, Icon::Close, x(7), x(7), x(17), p.muted);
                        return;
                    }
                    let selected = item.control_id as usize == d.primary;
                    let bg = if selected {
                        p.accent
                    } else {
                        mix(p.surface, p.text, 0.045)
                    };
                    let ink = if selected {
                        if p.light {
                            (255, 255, 255)
                        } else {
                            (8, 18, 24)
                        }
                    } else {
                        p.text
                    };
                    let border = if item.state & 16 != 0 || selected {
                        p.accent
                    } else {
                        p.border
                    };
                    let amount=super::progress(item.hwnd,item.state & 1 != 0,false);
                    let d=(x(2)-(amount*x(18) as f32).round() as i32).max(0);
                    design::box_bg(
                        item.dc,
                        RECT{left:r.left+d,top:r.top+d,right:r.right-d,bottom:r.bottom-d},
                        mix(bg,p.text,(amount*2.).max(0.)),
                        border,
                        x(10),
                    );
                    design::styled(
                        item.dc,
                        &window_text(item.hwnd),
                        r,
                        ink,
                        DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                        x(14),
                        500,
                    );
                });
                if saved != 0 {
                    let _ = RestoreDC(item.dc, saved);
                }
                });
                return LRESULT(1);
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                let request=ACTIVE.with(|v|v.try_borrow().ok().and_then(|d|d.as_ref()?.exit_request));
                if let Some(request)=request {
                    let mut r=RECT::default();
                    let remains_safe=msg!=WM_DPICHANGED&&GetWindowRect(hwnd,&mut r).is_ok()&&
                        anchor::exit_target(request).is_some_and(|live|
                            GetWindow(hwnd,GW_OWNER).ok()==Some(live.owner)&&anchor::fits(live.work,r));
                    // A display removed while the confirmation is visible must not
                    // leave an inaccessible or incorrectly scaled Yes button.
                    // Cancel rather than moving the settings window or guessing DPI.
                    if !remains_safe{
                        ACTIVE.with(|v|match v.try_borrow_mut(){
                            Ok(mut slot)=>{if let Some(d)=slot.as_mut(){d.answer=Some(99);}},
                            Err(_)=>{let _=PostMessageW(Some(hwnd),WM_CLOSE,WPARAM(0),LPARAM(0));}
                        });
                    }
                    return LRESULT(0)
                }
                return DefWindowProcW(hwnd,msg,wp,lp)
            }
            WM_CLOSE | WM_DESTROY | WM_COMMAND => {
                ACTIVE.with(|v| {
                    if let Some(d) = v.borrow_mut().as_mut() {
                        d.answer
                            .get_or_insert(if msg == WM_COMMAND { wp.0 & 65535 } else { 99 });
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    })
}
unsafe fn show(
    owner: HWND,
    title: &str,
    body: &str,
    labels: &[&str],
    compact: bool,
    theme: u32,
    warning: bool,
) -> usize {
    show_sized(owner,title,body,labels,compact,theme,warning,(0,0))
}
unsafe fn show_sized(
    owner: HWND,
    title: &str,
    body: &str,
    labels: &[&str],
    compact: bool,
    theme: u32,
    warning: bool,
    extra_dip:(i32,i32),
) -> usize {
    show_placed(owner,title,body,labels,compact,theme,warning,extra_dip,None,None)
}
// OBS's red rights notice and neutral explanation use the same multiline
// raster as the actual renderer; preserve the 22-DIP ink-to-button gap.
struct ObsInk { mask:Vec<u8>, probe_h:i32, bottom:i32 }
unsafe fn obs_ink(text:&str,width:i32,scale:f32,weight:i32)->Option<ObsInk>{
    let px=|n:i32|(n as f32*scale).round() as i32;
    if width<=0||px(15)<=0{return None}
    let surface=Surface::new(width,1)?;
    let font=design::font(px(15),weight);
    let old=SelectObject(surface.dc,HGDIOBJ(font.0));
    let text=loc::tr(text);
    let mut wide:Vec<_>=text.encode_utf16().collect();
    let mut rc=RECT{right:width,..Default::default()};
    let flags=DT_CENTER|DT_WORDBREAK|DT_NOPREFIX;
    let measured=DrawTextW(surface.dc,&mut wide,&mut rc,flags|DT_CALCRECT);
    SelectObject(surface.dc,old);
    if measured<=0||rc.bottom<=0{del_font(font);return None}
    let probe_h=rc.bottom.checked_add(px(80)).unwrap_or(i32::MAX).min(1_000_000/width);
    if probe_h<=px(12){del_font(font);return None}
    let mask=cover(font,text,width,probe_h,flags);del_font(font);
    let bottom=mask.chunks_exact(width as usize).rposition(|r|r.iter().any(|&a|a!=0))? as i32+1;
    (bottom<=probe_h-px(12)).then_some(ObsInk{mask,probe_h,bottom})
}
unsafe fn obs_crop_matches(text:&str,width:i32,scale:f32,weight:i32,h:i32,ink:&ObsInk)->bool{
    if h<ink.bottom||h>ink.probe_h{return false}
    let font=design::font((15.*scale).round() as i32,weight);
    let mask=cover(font,loc::tr(text),width,h,DT_CENTER|DT_WORDBREAK|DT_NOPREFIX);del_font(font);
    mask==ink.mask[..mask.len()]
}
unsafe fn obs_fit(alert:&str,body:&str,width:i32,area:RECT,preferred:f32)->Option<(i32,f32,i32)>{
    let aw=area.right.checked_sub(area.left)?.checked_sub(10)?;
    let ah=area.bottom.checked_sub(area.top)?.checked_sub(10)?;
    if aw<=0||ah<=0||width<=0||!preferred.is_finite()||preferred<=0.{return None}
    let mut scale=preferred.min(aw as f32/width as f32);
    for _ in 0..8 {
        if scale<=0.||!scale.is_finite(){return None}
        let px=|n:i32|(n as f32*scale).round() as i32;
        let w=px(width);let text_width=w-2*px(22);
        if w<=0||text_width<=0{return None}
        let Some(red)=obs_ink(alert,text_width,scale,600)else{scale*=0.9;continue};
        let Some(regular)=obs_ink(body,text_width,scale,400)else{scale*=0.9;continue};
        let alert_h=red.bottom.checked_add(px(8))?;
        let body_top=px(62).checked_add(alert_h)?.checked_add(px(4))?;
        let button_top=body_top.checked_add(regular.bottom)?.checked_add(px(22))?;
        let height=(button_top as f32/scale).ceil() as i32+60;
        let h=px(height);
        let body_h=h-px(70)-body_top;
        if h<=ah && w<=aw && h>0 {
            if obs_crop_matches(alert,text_width,scale,600,alert_h,&red)&&obs_crop_matches(body,text_width,scale,400,body_h,&regular){
                return Some((height,scale,alert_h))
            }
            return None;
        }
        scale*=((ah as f32/h.max(1) as f32).min(aw as f32/w.max(1) as f32).min(1.))*0.98;
    }
    None
}

unsafe fn show_placed(
    owner: HWND,
    title: &str,
    body: &str,
    labels: &[&str],
    compact: bool,
    theme: u32,
    warning: bool,
    extra_dip:(i32,i32),
    exit:Option<anchor::ExitRequest>,
    obs_alert:Option<&str>,
) -> usize {
    if ACTIVE.with(|v| v.borrow().is_some()) {
        return 99;
    }
    let cols = labels.len().min(3);
    let rows = labels.len().div_ceil(cols);
    let width = (if labels.len() > 2 { 488 } else { 432 }) + extra_dip.0;
    let estimated_text_height = body
        .split('\n')
        .map(|l| l.chars().map(|c| if c.is_ascii() || (c as u32)<0x2e80 {1usize} else {2}).sum::<usize>().div_ceil(40).max(1))
        .sum::<usize>()
        .max(2) as i32
        * 22;
    let measure=|text:&str,weight:i32|->Option<i32>{
        let surface=Surface::new(width.max(1),1)?;
        let font=design::font(15,weight);
        let old=SelectObject(surface.dc,HGDIOBJ(font.0));
        let mut wide:Vec<_>=text.encode_utf16().collect();
        let mut rc=RECT{right:width-44,..Default::default()};
        DrawTextW(surface.dc,&mut wide,&mut rc,DT_WORDBREAK|DT_NOPREFIX|DT_CALCRECT);
        SelectObject(surface.dc,old);del_font(font);Some(rc.bottom)
    };
    let warning_height=if warning{measure(loc::tr(crate::web_music::CONSENT),600).unwrap_or(46).max(46)+6}else{0};
    let text_height=if warning{measure(body,400).unwrap_or(estimated_text_height).max(32)+8}else{estimated_text_height};
    let height = 87 + text_height + rows as i32 * 50 + warning_height + extra_dip.1;
    // Resolve only after text measurement, immediately before native creation.
    // The main tray HWND has no meaningful size, position or target DPI.
    let target=if let Some(request)=exit{anchor::exit_target(request)}else{anchor::owned_target(owner)};
    let Some(target)=target else{return 99};
    let (owner,area,frame)=(target.owner,target.work,target.frame);
    let scale=anchor::fitted_scale(area,width,if obs_alert.is_some(){1}else{height},target.dpi).unwrap_or(0.);
    #[cfg(test)]
    let scale=BROWSER_QA_SCALE.with(|v|v.get()).unwrap_or(scale);
    let (height,scale,obs_alert_px)=if let Some(alert)=obs_alert {
        let Some(fit)=obs_fit(alert,body,width,area,scale) else{return 99};
        fit
    }else{(height,scale,0)};
    if scale <= 0. {
        return 99;
    }
    let mut d = Dialog {
        title: title.into(),
        body: body.into(),
        scale,
        theme,
        compact,
        answer: None,
        primary: if labels.len() > 3 { 0 } else { labels.len() },
        warning,
        warning_height,obs_alert:obs_alert.map(str::to_owned),obs_alert_px,rows,
        exit_request:exit,
    };
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let (w, h) = (px(width), px(height));
    let instance = GetModuleHandleW(None).unwrap_or_default();
    let class = w!("WaveBarNotice");
    RegisterClassExW(&WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        hInstance: instance.into(),
        lpszClassName: class,
        lpfnWndProc: Some(proc),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    });
    #[cfg(test)]
    let _ = frame;
    #[cfg(test)]
    let frame = RECT {
        left: -28000,
        top: -28000,
        right: -27000,
        bottom: -27000,
    };
    #[cfg(test)]
    let area = RECT {
        left: -28000,
        top: -28000,
        right: -24000,
        bottom: -24000,
    };
    let Some((x,y))=anchor::centered_position(area,frame,w,h) else{return 99};
    let Ok(win) = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class,
        &HSTRING::from(title),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        w,
        h,
        Some(owner),
        None,
        Some(instance.into()),
        None,
    ) else {
        return 99;
    };
    #[cfg(not(test))]
    let (scale,w,h)=if let Some(request)=exit {
        // A monitor can be disconnected between the first query and creation.
        // Re-evaluate the *same* anchor while the popup is still invisible;
        // never move the settings window or follow the cursor after opening.
        let result=anchor::exit_target(request).filter(|live|live.owner==owner)
            .and_then(|live|{
                let dpi=if anchor::owned_target(win).is_some_and(|created|created.work==live.work){GetDpiForWindow(win).max(96)}else{live.dpi};
                let scale=anchor::fitted_scale(live.work,width,height,dpi)?;
                let (w,h)=((width as f32*scale).round() as i32,(height as f32*scale).round() as i32);
                let (x,y)=anchor::centered_position(live.work,live.frame,w,h)?;
                SetWindowPos(win,None,x,y,w,h,SWP_NOZORDER|SWP_NOACTIVATE).ok()?;
                Some((scale,w,h))
            });
        let Some(result)=result else{let _=DestroyWindow(win);return 99};
        result
    }else{(scale,w,h)};
    d.scale=scale;
    let px=|n:i32|(n as f32*scale).round() as i32;
    ACTIVE.with(|v| *v.borrow_mut() = Some(d));
    rounded_popup(win,w,h,px(30));
    let mut buttons = Vec::new();
    for (i, &label) in labels.iter().chain([&"×"]).enumerate() {
        let close = i == labels.len();
        let col = i % cols;
        let row = i / cols;
        let n = cols.min(labels.len() - row * cols) as i32;
        let bw = if close { 32 } else { (width - 34) / n - 10 };
        let (x, y, id) = if close {
            (width - 42, 10, 99)
        } else {
            (
                22 + col as i32 * (bw + 10),
                height - 10 - 50 * (rows - row) as i32,
                i + 1,
            )
        };
        if let Ok(button) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            &HSTRING::from(label),
            WS_VISIBLE | WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            px(x),
            px(y),
            px(bw),
            px(if close { 32 } else { 40 }),
            Some(win),
            Some(HMENU(id as *mut _)),
            Some(instance.into()),
            None,
        ) {
            design::button(button);
            buttons.push(button);
        }
    }
    let enabled = IsWindowEnabled(owner).as_bool();
    if enabled {
        let _ = EnableWindow(owner, false);
    }
    let _ = ShowWindow(win, SW_SHOW);
    let _ = RedrawWindow(
        Some(win),
        None,
        None,
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
    if let Some(first) = buttons.first() {
        let _ = SetFocus(Some(*first));
    }
    let mut msg = MSG::default();
    while ACTIVE.with(|v| v.borrow().as_ref().is_some_and(|d| d.answer.is_none())) {
        let ret = GetMessageW(&mut msg, None, 0, 0).0;
        if ret <= 0 {
            if ret == 0 {
                PostQuitMessage(msg.wParam.0 as i32)
            }
            break;
        }
        if msg.hwnd == win || buttons.contains(&msg.hwnd) {
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 27 {
                break;
            }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 13 {
                if buttons.contains(&msg.hwnd) {
                    send(msg.hwnd, BM_CLICK, WPARAM(0), LPARAM(0));
                }
                continue;
            }
            if IsDialogMessageW(win, &msg).as_bool() {
                continue;
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    let answer = ACTIVE
        .with(|v| v.borrow_mut().take().and_then(|d| d.answer))
        .unwrap_or(99);
    if enabled && IsWindow(Some(owner)).as_bool() {
        let _ = EnableWindow(owner, true);
        if IsWindowVisible(owner).as_bool() && (exit.is_none()||!IsIconic(owner).as_bool()) {
            let _ = SetActiveWindow(owner);
        }
    }
    let _ = DestroyWindow(win);
    #[cfg(test)]
    assert_ne!(answer, 98, "click did not reach the native control");
    answer
}
pub(crate) unsafe fn info(owner: HWND, title: &str, body: &str) {
    show(
        owner,
        title,
        body,
        &[loc::tr("Закрыть")],
        false,
        UI_THEME.get(),
        false,
    );
}
pub(crate) unsafe fn select(owner: HWND, body: &str, options: &[&str]) -> Option<usize> {
    select_browser(owner, body, options, true)
}
pub(crate) unsafe fn select_copy_target(owner: HWND, body: &str, options: &[&str]) -> Option<usize> {
    select_browser(owner, body, options, false)
}
unsafe fn select_browser(owner: HWND, body: &str, options: &[&str], installation: bool) -> Option<usize> {
    let mut labels = vec![loc::tr("Отмена")];
    labels.extend_from_slice(options);
    show(
        owner,
        loc::tr("Музыка в браузере"),
        body,
        &labels,
        false,
        UI_THEME.get(),
        installation,
    )
    .checked_sub(2)
    .filter(|i| *i < options.len())
}
pub(crate) unsafe fn restore_browser_package(owner: HWND, title: &str, body: &str) -> bool {
    show(owner, title, body, &[loc::tr("Отмена"), loc::tr("Восстановить")],
         false, UI_THEME.get(), false) == 2
}
pub(crate) unsafe fn setup_fallback(owner: HWND, body: &str) -> usize {
    show(owner, loc::tr("Музыка в браузере"), body,
         &[loc::tr("Закрыть"), loc::tr("Скопировать путь"), loc::tr("Открыть папку")],
         false, UI_THEME.get(), false)
}
pub(super) unsafe fn translation_fallback(owner: HWND) -> bool {
    // Extra room for the disclosure and refusal label at fractional DPI.
    show_sized(owner,loc::tr(crate::translation_consent::TITLE),loc::tr(crate::translation_consent::BODY),
         &[loc::tr("Только локальный перевод"),loc::tr("Разрешить резерв")],
         false,UI_THEME.get(),false,(24,12))==2
}
pub(super) unsafe fn confirm_profile_action(owner:HWND,title:&str,body:&str)->bool{
    // A translated explanation and a 32-character profile name may each wrap.
    // Leave room here without changing the general dialogs or their safe initial focus.
    show_sized(owner,title,body,&[loc::tr("Отмена"),loc::tr("Да")],false,UI_THEME.get(),false,(24,40))==2
}


// This acknowledges the notice, not any license or ownership claim.
// Cancel, Escape, close and a missing choice leave OBS metadata-only.
pub(super) unsafe fn confirm_obs_rights(owner:HWND,title:&str,alert:&str,body:&str)->bool{
    show_placed(owner,title,body,&[loc::tr("Отмена"),loc::tr("Понятно")],false,UI_THEME.get(),false,(24,0),None,Some(alert))==2
}

pub(super) unsafe fn ask(owner: HWND, title: &str, body: &str, discard: bool) -> MESSAGEBOX_RESULT {
    let mut labels = vec![loc::tr("Отмена")];
    if discard {
        labels.push(loc::tr("Нет"))
    }
    labels.push(loc::tr("Да"));
    match show(
        owner,
        title,
        body,
        &labels,
        false,
        UI_THEME.get(),
        false,
    ) {
        2 if discard => IDNO,
        n if n == labels.len() => IDYES,
        _ => IDCANCEL,
    }
}
pub(crate) unsafe fn exit(main: HWND, theme: u32, invocation:Option<POINT>, widget:Option<HWND>) -> bool {
    show_placed(
        main,
        loc::tr("Выйти из WaveBar?"),
        &format!("{}\n{DISPLAY_RELEASE_NAME}", loc::tr("Музыка продолжит играть.")),
        &[loc::tr("Отмена"), loc::tr("Выйти")],
        true,
        theme,
        false,
        (0,0),
        Some(anchor::ExitRequest{main,invocation,widget}),None,
    ) == 2
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore="Native private desktop browser chooser raster fixture"]
    fn native_browser_chooser_compact_all_locales_and_dpi(){
        unsafe extern "system" fn drive(_:HWND,_:u32,id:usize,_:u32){
            let _=KillTimer(None,id);
            let win=windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
            let checked=ACTIVE.with(|v|{
                let state=v.borrow();
                let Some(d)=state.as_ref() else{return false};
                if win.0.is_null(){return false}
                let mut r=RECT::default();let mut wr=RECT::default();
                if GetClientRect(win,&mut r).is_err()||GetWindowRect(win,&mut wr).is_err(){return false}
                let Some(s)=Surface::new(r.right,r.bottom) else{return false};
                let (_,labels)=crate::web_music::browser_chooser_fixture();
                let expected:Vec<&str>=std::iter::once(loc::tr("Отмена")).chain(labels).collect();
                let mut rects=Vec::new();
                for (i,label) in expected.iter().enumerate(){
                    let Ok(button)=GetDlgItem(Some(win),(i+1) as i32) else{return false};
                    let mut wide=[0u16;128];let n=GetWindowTextW(button,&mut wide);
                    if n<=0||String::from_utf16_lossy(&wide[..n as usize])!=*label{return false}
                    let mut br=RECT::default();if GetWindowRect(button,&mut br).is_err(){return false}
                    if br.left<wr.left||br.right>wr.right||br.top<wr.top||br.bottom>wr.bottom{return false}
                    rects.push(br);
                }
                if GetDlgItem(Some(win),(expected.len()+1) as i32).is_ok(){return false}
                for (i,a) in rects.iter().enumerate(){for b in rects.iter().skip(i+1){
                    if a.left<b.right&&b.left<a.right&&a.top<b.bottom&&b.top<a.bottom{return false}
                }}
                let first=rects.iter().map(|b|b.top-wr.top).min().unwrap_or(0);
                let measure=|text:&str,weight:i32|{
                    let f=design::font(d.px(15),weight);
                    let old=SelectObject(s.dc,HGDIOBJ(f.0));
                    let mut wide:Vec<_>=text.encode_utf16().collect();
                    let mut rc=RECT{right:r.right-d.px(44),..Default::default()};
                    DrawTextW(s.dc,&mut wide,&mut rc,DT_WORDBREAK|DT_NOPREFIX|DT_CALCRECT);
                    SelectObject(s.dc,old);del_font(f);rc.bottom
                };
                let warning_h=measure(loc::tr(crate::web_music::CONSENT),600);
                let body_h=measure(&d.body,400);
                let fits=warning_h<=d.px(d.warning_height) && d.px(62+d.warning_height)+body_h<=first-d.px(4);
                eprintln!("browser chooser lang={} scale={} w={} h={} warning measured={} allocated={} body measured={} first-button={} fits={}",loc::current(),d.scale,r.right,r.bottom,warning_h,d.px(d.warning_height),body_h,first,fits);

                if let Some(dir)=std::env::var_os("WAVEBAR_QA_BROWSER_NATIVE_DIR"){
                    send(win,WM_PRINT,WPARAM(s.dc.0 as usize),LPARAM((PRF_CLIENT|PRF_CHILDREN|PRF_ERASEBKGND) as isize));
                    let _=GdiFlush();
                    let mut b=Buf::new(r.right,r.bottom,0);
                    for (i,p) in b.px.iter_mut().enumerate(){*p=0xff000000|*s.bits.add(i)}
                    crate::app_tests::save(std::path::PathBuf::from(dir).join(format!("browser-{}-{}.bmp",loc::current(),(d.scale*100.) as u32)),&b);
                }
                fits
            });
            BROWSER_QA_OK.with(|v|v.set(checked));
            if let Ok(button)=GetDlgItem(Some(win),1){
                send(button,WM_LBUTTONDOWN,WPARAM(1),LPARAM(0x00090009));
                send(button,WM_LBUTTONUP,WPARAM(0),LPARAM(0x00090009));
            }
            ACTIVE.with(|v|{if let Some(d)=v.borrow_mut().as_mut(){d.answer.get_or_insert(98);}});
        }
        let old=LANG.load(Ordering::Relaxed);
        struct Restore(u32);impl Drop for Restore{fn drop(&mut self){LANG.store(self.0,Ordering::Relaxed);BROWSER_QA_SCALE.with(|v|v.set(None));}}
        let _restore=Restore(old);
        unsafe{
            let parent=create_panel(HWND::default()).unwrap();let _=SetWindowPos(parent,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
            for &lang in &loc::IDS[1..]{
                LANG.store(lang,Ordering::Relaxed);
                for scale in [1.,1.25,1.5,2.]{
                    BROWSER_QA_SCALE.with(|v|v.set(Some(scale)));
                    BROWSER_QA_OK.with(|v|v.set(false));
                    let (body,labels)=crate::web_music::browser_chooser_fixture();
                    assert_ne!(SetTimer(None,0,150,Some(drive)),0);
                    assert!(select(parent,&body,&labels).is_none());
                    assert!(BROWSER_QA_OK.with(|v|v.get()),"chooser geometry/localization lang={lang} scale={scale}");
                }
            }
            let _=DestroyWindow(parent);
        }
    }
    #[test]
    fn native_notice_cancel_and_browser_choice() {
        unsafe extern "system" fn drive(_: HWND, _: u32, id: usize, _: u32) {
            let _ = KillTimer(None, id);
            let win = windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
            if !win.0.is_null() && ACTIVE.with(|v| v.borrow().is_some()) {
                if let Some(dir) = std::env::var_os("WAVEBAR_QA_DIR") {
                    let mut r = RECT::default();
                    let _ = GetClientRect(win, &mut r);
                    if let Some(s) = Surface::new(r.right, r.bottom) {
                        {
                            send(
                                win,
                                WM_PRINT,
                                WPARAM(s.dc.0 as usize),
                                LPARAM((PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as isize),
                            );
                            let _ = GdiFlush();
                            let mut b = Buf::new(r.right, r.bottom, 0);
                            for (i, p) in b.px.iter_mut().enumerate() {
                                *p = 0xff000000 | *s.bits.add(i);
                            }
                            let name = ACTIVE
                                .with(|v| {
                                    v.borrow().as_ref().map(|d| {
                                        if d.compact {
                                            "exit"
                                        } else if d.title == loc::tr("Проверить обновления")
                                        {
                                            "updates"
                                        } else if d.title == loc::tr("Свои домены") {
                                            "domains"
                                        } else {
                                            "browser"
                                        }
                                    })
                                })
                                .unwrap_or("other");
                            crate::app_tests::save(
                                std::path::PathBuf::from(dir).join(format!("dialog-{name}.bmp")),
                                &b,
                            );
                        }
                    }
                }
                let id = if GetDlgItem(Some(win), 7).is_ok() {
                    7
                } else if GetDlgItem(Some(win), 2).is_ok() {
                    99
                } else {
                    1
                };
                if let Ok(button) = GetDlgItem(Some(win), id) {
                    send(button, WM_LBUTTONDOWN, WPARAM(1), LPARAM(0x00090009));
                    send(button, WM_LBUTTONUP, WPARAM(0), LPARAM(0x00090009));
                }
                ACTIVE.with(|v| {
                    if let Some(d) = v.borrow_mut().as_mut() {
                        d.answer.get_or_insert(98);
                    }
                });
            } else {
                ACTIVE.with(|v| {
                    if let Some(d) = v.borrow_mut().as_mut() {
                        d.answer = Some(99)
                    }
                });
            }
        }
        unsafe {
            LANG.store(2, Ordering::Relaxed);
            let parent = create_panel(HWND::default()).unwrap();
            UI_THEME.set(1);
            assert_ne!(SetTimer(None, 0, 150, Some(drive)), 0);
            info(
                parent,
                loc::tr("Проверить обновления"),
                &format!(
                    "{DISPLAY_RELEASE_NAME}\n{}",
                    loc::tr("У вас последняя версия WaveBar.")
                ),
            );
            assert_ne!(SetTimer(None, 0, 150, Some(drive)), 0);
            crate::web_music::setup(parent, true);
            let _ = SetWindowPos(
                parent,
                None,
                -28000,
                -28000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            assert_ne!(SetTimer(None, 0, 150, Some(drive)), 0);
            assert_eq!(
                select(
                    parent,
                    loc::tr(crate::web_music::SETUP_INFO),
                    &[
                        "Chrome",
                        "Edge",
                        "Firefox",
                        "Opera",
                        "Yandex",
                        "Brave"
                    ]
                ),
                Some(5)
            );
            assert_ne!(SetTimer(None, 0, 150, Some(drive)), 0);
            assert!(!exit(parent, 7,None,None));
            assert!(IsWindowEnabled(parent).as_bool());
            let _ = DestroyWindow(parent);
        }
    }
}
