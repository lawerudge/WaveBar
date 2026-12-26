//! Switch sections as a single frame. Child windows and painted separators
//! share their final layout throughout the change.
use super::*;

pub(super) const TIMER: usize = 0x75b;
const COVER: Duration = Duration::from_millis(60);
const REVEAL: Duration = Duration::from_millis(110);

// One timeline, including time spent switching and painting behind the veil.
fn opacity_at(elapsed: Duration) -> Option<u8> {
    if elapsed >= COVER + REVEAL { return None; }
    let ease = |t: f32| t * t * (3. - 2. * t);
    let alpha = if elapsed < COVER {
        ease(elapsed.as_secs_f32() / COVER.as_secs_f32())
    } else {
        1. - ease((elapsed - COVER).as_secs_f32() / REVEAL.as_secs_f32())
    };
    Some((alpha * 255.).round() as u8)
}

#[cfg(test)]
#[derive(Default, Debug)]
pub(super) struct Timing {
    first_tick: Option<Duration>,
    cover_at: Duration,
    switch: Duration,
    redraw: Duration,
    pub(super) preview: Duration,
    pub(super) font_draws: usize,
    pub(super) font_copies: usize,
    finished: Option<Duration>,
}
#[cfg(test)]
thread_local! { pub(super) static FADE_TIMING: RefCell<Timing> = RefCell::new(Timing::default()); }

struct Fade {
    layer: HWND,
    solid: Surface,
    target: u32,
    start: Instant,
    revealed: bool,
    widget_pair: bool,
    reveal_start: Option<Instant>,
}
thread_local! {static FADE:RefCell<Option<Fade>>=const{RefCell::new(None)};}

#[cfg(test)]
pub(super) fn animating() -> bool {
    FADE.with(|v| v.borrow().is_some())
}

impl Fade {
    unsafe fn opacity(&self, value: u8) -> bool {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: value,
            AlphaFormat: 0,
        };
        UpdateLayeredWindow(
            self.layer,
            None,
            None,
            Some(&SIZE {
                cx: self.solid.w,
                cy: self.solid.h,
            }),
            Some(self.solid.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_ok()
    }
}

// A uniform veil over the form only. The original controls remain in place and
// accessible, no screenshots, parent-window alpha changes or nested event loop.
pub(super) fn select(page: u32) {
    let page=connections::page(page);
    let Some((hwnd, area, old)) = PANEL.with(|state| {
        let p = state.borrow();
        let p = p.as_ref()?;
        let top = if p.expanded_card || page == CARD {
            PREVIEW_Y
        } else {
            PREVIEW_Y + PREVIEW_H
        };
        Some((
            p.hwnd,
            RECT {
                left: p.inset+p.px(SIDE),
                top: p.px(top),
                right: p.inset + p.px(WIDTH as i32),
                bottom: p.px(FOOTER_Y) + p.extra_y,
            },
            p.page,
        ))
    }) else {
        return;
    };
    unsafe {
        cancel(hwnd);
        if page == old {
            close_overlay();
            return;
        }
        let mut animations = windows::core::BOOL(1);
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animations as *mut windows::core::BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if !animations.as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            switch(page);
            return;
        }
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if w < 1 || h < 1 || w as i64 * h as i64 > 12_000_000 {
            switch(page);
            return;
        }
        let Some(solid) = Surface::new(w, h) else {
            switch(page);
            return;
        };
        fill(
            solid.dc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            ui_palette().bg,
        );
        let Ok(layer) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!(""),
            WS_CHILD,
            area.left,
            area.top,
            w,
            h,
            Some(hwnd),
            None,
            None,
            None,
        ) else {
            switch(page);
            return;
        };
        let effect = Fade {
            layer,
            solid,
            target: page,
            start: Instant::now(),
            revealed: false,
            widget_pair: segments::widget_page(old) && segments::widget_page(page),
            reveal_start: None,
        };
        if !effect.opacity(1)
            || SetWindowPos(
                layer,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_err()
            || SetTimer(Some(hwnd), TIMER, 12, None) == 0
        {
            let _ = DestroyWindow(layer);
            switch(page);
            return;
        }
        sidebar::intent(hwnd,old,Some(page));
        FADE.with(|v| *v.borrow_mut() = Some(effect));
    }
}

pub(super) unsafe fn cancel(hwnd: HWND) {
    let old = FADE.with(|v| v.borrow_mut().take());
    if let Some(old) = old {
        if let Some(page)=PANEL.with(|p|p.try_borrow().ok()?.as_ref().map(|p|p.page)){
            sidebar::intent(hwnd,page,None);
        }
        let _ = KillTimer(Some(hwnd), TIMER);
        if IsWindow(Some(old.layer)).as_bool() {
            let _ = DestroyWindow(old.layer);
        }
    }
}

pub(super) unsafe fn tick(hwnd: HWND) {
    let Some(mut f) = FADE.with(|v| v.borrow_mut().take()) else {
        return;
    };
    let mut elapsed = f.start.elapsed();
    #[cfg(test)]
    FADE_TIMING.with(|m| { m.borrow_mut().first_tick.get_or_insert(elapsed); });
    if !f.revealed && elapsed >= COVER {
        // Even a very late first tick must commit the new controls exactly once.
        f.opacity(255);
        #[cfg(test)]
        let before_switch = Instant::now();
        switch(f.target);
        #[cfg(test)]
        let before_paint = Instant::now();
        // The large widget previews and their controls are already invalidated.
        // Leave the veil opaque for their queued paints, so posted motion frames
        // can run between them instead of waiting for one whole-window redraw.
        if !f.widget_pair {
            let _ = RedrawWindow(Some(hwnd), None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
        f.revealed = true;
        #[cfg(test)]
        FADE_TIMING.with(|m| {
            let mut m = m.borrow_mut();
            m.cover_at = before_switch.duration_since(f.start);
            m.switch = before_paint.duration_since(before_switch);
            m.redraw = before_paint.elapsed();
        });
        if f.widget_pair {
            FADE.with(|v| *v.borrow_mut() = Some(f));
            return;
        }
        elapsed = f.start.elapsed();
    }
    // Ordinary WM_PAINT is dispatched before this WM_TIMER. Preserve the full
    // reveal after the newly laid-out controls have had their first paint.
    if f.widget_pair && f.revealed {
        let start = *f.reveal_start.get_or_insert_with(Instant::now);
        elapsed = COVER + start.elapsed();
    }
    let Some(alpha) = opacity_at(elapsed) else {
        let _ = KillTimer(Some(hwnd), TIMER);
        let _ = DestroyWindow(f.layer);
        #[cfg(test)]
        FADE_TIMING.with(|m| m.borrow_mut().finished = Some(f.start.elapsed()));
        return;
    };
    if !f.revealed || alpha != 255 { f.opacity(alpha); }
    FADE.with(|v| *v.borrow_mut() = Some(f));
}

pub(super) fn switch(page: u32) {
    let page=connections::page(page);
    // Never disable redraw on the layered top-level window. Win32 would
    // remove WS_VISIBLE and briefly expose the desktop between pages.
    let Some((hwnd, body, previous, overlay)) = PANEL.with(|state| {
        let mut state = state.borrow_mut();
        let panel = state.as_mut()?;
        if page == panel.page || page as usize >= panel.pages.len() {
            return None;
        }
        let previous = panel.page;
        let overlay = panel.expanded_card || panel.diff_open;
        panel.page = page;
        panel.expanded_card = page == CARD;
        panel.diff_open = false;
        panel.show_page();
        let body = RECT {
            left: panel.inset+panel.px(SIDE),
            top: panel.px(PREVIEW_Y + PREVIEW_H),
            right: panel.inset + panel.px(WIDTH as i32),
            bottom: panel.px(FOOTER_Y),
        };
        Some((panel.hwnd, body, previous, overlay))
    }) else {
        return;
    };
    sidebar::intent(hwnd,page,None);
    restart_preview(Some(match page {
        CARD => 7,
        KARAOKE | TRANSITIONS | WORDS | TIMING | TRANSLATION | MODELS_PAGE => 6,
        _ => 0,
    }));
    refresh();
    unsafe { finder::reveal(hwnd,page); }
    // show_page already invalidated the parent, including the header. Mark
    // the affected children too, without invalidating the header again.
    unsafe {
        if segments::widget_page(previous) && segments::widget_page(page) {
            // The header, sidebar and footer don't move when the preview grows.
            let region = PANEL.with(|state| state.borrow().as_ref().map(|p| RECT {
                left: body.left, top: p.px(PREVIEW_Y), right: body.right,
                bottom: p.px(FOOTER_Y) + p.extra_y,
            }));
            if let Some(region)=region {
                // Widget and Card now own separate rail buttons. The immediate
                // switch path must paint both selection states without a fade.
                for page in [previous,page] {
                    if let Ok(button)=GetDlgItem(Some(hwnd),GROUP_START+page_group(page) as i32){
                        let _=InvalidateRect(Some(button),None,false);
                    }
                }
                let _ = RedrawWindow(Some(hwnd),Some(&region),None,RDW_INVALIDATE|RDW_ALLCHILDREN);
                return;
            }
        }
        if overlay || page == CARD {
            let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
            return;
        }
        for page in [previous, page] {
            if let Ok(button) = GetDlgItem(Some(hwnd), GROUP_START + page_group(page) as i32) {
                let _ = InvalidateRect(Some(button), None, false);
            }
        }
        let _ = RedrawWindow(
            Some(hwnd),
            Some(&body),
            None,
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }
}

pub(super) fn repaint(hwnd: HWND) {
    unsafe {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        let _ = GdiFlush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_fade_accounts_for_synchronous_paint_time() {
        let at = |ms| opacity_at(Duration::from_millis(ms));
        assert_eq!(at(0), Some(0));
        assert_eq!(at(30), Some(128));
        assert_eq!(at(60), Some(255));
        assert_eq!(at(115), Some(128)); // 55 ms spent switching and painting
        assert_eq!(at(170), None);
        assert_eq!(at(383), None);
    }

    #[test]
    fn fast_switching_leaves_only_the_selected_page_at_its_layout() {
        let hwnd = create_panel(HWND::default()).expect("create hidden settings panel");
        let page_positions = || {
            PANEL.with(|panel| {
                let panel = panel.borrow();
                panel
                    .as_ref()
                    .unwrap()
                    .pages
                    .iter()
                    .map(|controls| {
                        controls
                            .iter()
                            .map(|&control| {
                                let mut rect = RECT::default();
                                unsafe {
                                    GetWindowRect(control, &mut rect).unwrap();
                                }
                                (rect.left, rect.top)
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
        };
        let initial_positions = page_positions();
        let assert_page = |page| {
            switch(page);
            let draft=draft_values().0;
            let applied=values().0;
            PANEL.with(|state| {
                let state = state.borrow();
                let panel = state.as_ref().unwrap();
                for (id, controls) in panel.pages.iter().enumerate() {
                    for &control in controls {
                        let visible = unsafe { GetWindowLongW(control, GWL_STYLE) } as u32
                            & WS_VISIBLE.0
                            != 0;
                        let button = unsafe { GetDlgCtrlID(control) };
                        let manual_width = panel.bindings.iter().any(|b| {
                            b.field == Field::ManualWidth
                                && (b.hwnd == control || b.caption == control)
                        });
                        let expected = id == page as usize && unsafe {
                            context_help::conditional_visibility_for_test(panel,button,&draft,&applied)
                        }.unwrap_or(!manual_width && button != context_help::MANUAL && button!=connections::BODY);
                        assert_eq!(
                            visible,
                            expected,
                            "unexpected visibility on {page} for {button}"
                        );
                    }
                }
            });
            assert_eq!(
                initial_positions,
                page_positions(),
                "tab {page} changed layout"
            );
            assert!(!unsafe { IsWindowVisible(hwnd).as_bool() });
        };
        // Preserve the original rapid navigation sequence and all geometry /
        // nonselected page / hidden owner assertions.
        for page in [3, 5, 1, 2, 4, SOURCE_PAGE, 6, 8, 7, 0, 4] {assert_page(page);}

        // Independent, concrete regression for the first failing ID: default
        // cover=true, effect=5 makes CoverSpeed enabled. The warning MUST be
        // hidden, then visible after disabling cover, then hidden again.
        let shown=|h|unsafe{GetWindowLongW(h,GWL_STYLE) as u32&WS_VISIBLE.0!=0};
        let enabled=|h|unsafe{GetWindowLongW(h,GWL_STYLE) as u32&WS_DISABLED.0==0};
        let controls=|field|PANEL.with(|v|{
            let p=v.borrow();let p=p.as_ref().unwrap();
            let b=p.bindings.iter().find(|b|b.field==field).unwrap();
            let (id,help)=context_help::warning_ids_for_test(field);
            (b.hwnd,unsafe{GetDlgItem(Some(hwnd),id).unwrap()},help.map(|id|unsafe{GetDlgItem(Some(hwnd),id).unwrap()}))
        });
        assert_page(5);
        let (speed,warning,_)=controls(Field::CoverSpeed);
        assert_eq!(unsafe{GetDlgCtrlID(warning)},7441);
        assert!(draft_values().0.cover&&draft_values().0.cover_fx!=0);
        assert!(shown(speed)&&enabled(speed)&&!shown(warning));
        stage(Field::Cover,0);refresh();assert_page(5);
        assert!(shown(speed)&&!enabled(speed)&&shown(warning));
        assert!(window_text(warning).contains(loc::tr("Форма")));
        assert_page(3);assert!(!shown(warning));
        assert_page(5);assert!(shown(warning)&&!enabled(speed));
        stage(Field::Cover,1);refresh();assert_page(5);
        assert!(shown(speed)&&enabled(speed)&&!shown(warning));

        // A pre-existing question mark is not lost when replaced by a
        // prerequisite warning. Exercise the real TranslationPack binding and
        // both sides of the genuine LocalOnly dependency. This page's existing
        // model-status details can legitimately reflow, so check the three
        // actual control rectangles directly, not unrelated status geometry.
        switch(MODELS_PAGE);
        let (pack,warning,help)=controls(Field::TranslationPack);
        let help=help.expect("model pack has existing help");
        let rect=|h| unsafe{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
        let before=[rect(pack),rect(warning),rect(help)];
        assert!(shown(pack)&&enabled(pack)&&!shown(warning)&&shown(help));
        stage(Field::LocalOnly,1);refresh();
        assert!(shown(pack)&&!enabled(pack)&&shown(warning)&&!shown(help));
        assert!(window_text(warning).contains(loc::tr("Только локальные тексты")));
        assert_eq!([rect(pack),rect(warning),rect(help)],before);
        switch(4);
        assert!(!shown(pack)&&!shown(warning)&&!shown(help));
        switch(MODELS_PAGE);
        assert!(shown(pack)&&!enabled(pack)&&shown(warning)&&!shown(help));
        stage(Field::LocalOnly,0);refresh();
        assert!(shown(pack)&&enabled(pack)&&!shown(warning)&&shown(help));
        assert_eq!([rect(pack),rect(warning),rect(help)],before);
        assert!(!unsafe{IsWindowVisible(hwnd).as_bool()});
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
    }
}

#[cfg(test)]
#[path = "rc54_regressions.rs"]
mod rc54_regressions;
