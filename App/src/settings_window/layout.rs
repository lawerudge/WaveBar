//! Controls keep their HWND, input state and logical bounds across resizes.
use super::*;

// A hidden page may keep its old native font until the next visit. Share
// those handles, freeing them when the last referencing page is laid out.
#[derive(Default)]
pub(super) struct Fonts {
    pub font: HFONT,
    pub medium: HFONT,
    pub navigation: HFONT,
    pub title_font: HFONT,
    pub section_font: HFONT,
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.font, self.medium, self.navigation, self.title_font, self.section_font] {
            if !font.0.is_null() {
                del_font(font);
            }
        }
    }
}

pub(super) struct Bounds {
    pub hwnd: HWND,
    pub id: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub combo_height: i32,
    pub search_label: Option<String>,
    pub joined: bool,
    pub page: Option<usize>,
}

// Adjacent native child windows must share *the same* rounded pixel boundary.
pub(super) fn joined_width(x:i32, w:i32, scale:f32)->i32 {
    ((x+w) as f32 * scale).round() as i32 - (x as f32 * scale).round() as i32
}

#[derive(Default)]
pub(super) struct Batch(Vec<(HWND, i32, i32, i32, i32, SET_WINDOW_POS_FLAGS)>);
impl Batch {
    pub unsafe fn show(&mut self, hwnd: HWND, visible: bool) {
        if (GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0) != visible {
            let action = if visible {
                SWP_SHOWWINDOW
            } else {
                SWP_HIDEWINDOW
            };
            self.0
                .push((hwnd, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | action));
        }
    }

    pub fn place(&mut self, hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
        self.0.push((hwnd, x, y, w, h, SWP_NOCOPYBITS));
    }

    // Children move together. The caller invalidates the final layout once.
    pub unsafe fn commit(self) {
        if self.0.is_empty() {
            return;
        }
        let base = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
        let batch = BeginDeferWindowPos(self.0.len() as i32).and_then(|mut batch| {
            for &(hwnd, x, y, w, h, flags) in &self.0 {
                batch = DeferWindowPos(batch, hwnd, None, x, y, w, h, base | flags)?;
            }
            EndDeferWindowPos(batch)
        });
        if batch.is_err() {
            for (hwnd, x, y, w, h, flags) in self.0 {
                let _ = SetWindowPos(hwnd, None, x, y, w, h, base | flags);
            }
        }
    }
}

impl Panel {
    pub(super) fn preview_height(&self) -> i32 {
        if self.expanded_card {
            320
        } else {
            PREVIEW_H
        }
    }

    unsafe fn resize_controls(&mut self, scale: f32, inset: i32, extra_y: i32) {
        let scale_changed = (self.scale - scale).abs() >= 0.0001;
        self.scale = scale;
        self.inset = inset;
        self.extra_y = extra_y;
        UI_SCALE.with(|v| v.set(scale));
        for saved in &mut self.pending_layout {
            saved.get_or_insert_with(|| self.fonts.clone());
        }
        if scale_changed {
            self.create_fonts();
        }
        self.layout_page(true);
    }

    pub(super) unsafe fn ensure_page_layout(&mut self) {
        if self.pending_layout[self.page as usize].is_some() {
            self.layout_page(false);
        }
    }

    unsafe fn layout_page(&mut self, common: bool) {
        let page = self.page as usize;
        let font_combo = self
            .bindings
            .iter()
            .find(|b| b.field == Field::Font)
            .map(|b| b.hwnd);
        let mut batch = Batch::default();
        for b in &self.bounds {
            if !b.page.map_or(common, |p| p == page) {
                continue;
            }
            let font = self.control_font(b.id);
            let changed_font = send(b.hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0 != font.0 as isize;
            if changed_font {
                send(b.hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
            }
            if b.combo_height > 0 {
                let row = if Some(b.hwnd) == font_combo { 33 } else { list_scroll::ROW_DIP };
                send(
                    b.hwnd,
                    CB_SETITEMHEIGHT,
                    WPARAM(0),
                    LPARAM(self.px(row) as isize),
                );
                let field = (self.px(b.combo_height) - 6).max(self.px(21));
                send(
                    b.hwnd,
                    CB_SETITEMHEIGHT,
                    WPARAM(usize::MAX),
                    LPARAM(field as isize),
                );
            }
            let x = self.px(b.x)
                + if matches!(b.id, MINIMIZE | MAXIMIZE | CLOSE) {
                    2 * self.inset
                } else {
                    self.inset
                };
            let y = self.px(b.y) + if b.y >= FOOTER_Y { self.extra_y } else { 0 };
            let h = if b.hwnd == self.preview {
                self.preview_height()
            } else {
                b.h
            };
            let width = if b.joined { joined_width(b.x, b.w, self.scale) } else { self.px(b.w) };
            batch.place(b.hwnd, x, y, width, self.px(h));
        }
        batch.commit();
        self.pending_layout[page] = None;
    }

    pub(super) fn create_fonts(&mut self) {
        // Fit all sidebar labels together, once per layout instead of per paint.
        let mut size = self.px(16);
        let navigation = loop {
            let font = design::font(size, 600);
            if size <= self.px(12) || GROUPS.iter().all(|(name,_)|
                mask_text_width(font,loc::tr(name)) <= self.px(154)) {
                break font;
            }
            del_font(font);
            size -= 1;
        };
        self.fonts = std::rc::Rc::new(Fonts {
            navigation,
            font: design::font(self.px(16), 400),
            medium: design::font(self.px(16), 500),
            title_font: design::font(self.px(27), 650),
            section_font: design::font(self.px(19), 600),
        });
    }

    pub(super) fn control_font(&self, id: i32) -> HFONT {
        match id {
            SECTION => self.fonts.section_font,
            profiles::LABEL => self.fonts.medium,
            _ => self.fonts.font,
        }
    }
}

// Move every HWND synchronously. Coalesce paint requests in the native update
// region, so a second size notification cannot force a superseded frame.
pub(super) unsafe fn resize(hwnd: HWND) {
    let mut rc = RECT::default();
    if GetClientRect(hwnd, &mut rc).is_err()
        || rc.right < 1
        || rc.bottom < 1
        || IsIconic(hwnd).as_bool()
    {
        return;
    }
    let scale = (rc.right as f32 / WIDTH).min(rc.bottom as f32 / WH);
    let inset = (rc.right - (WIDTH * scale).round() as i32) / 2;
    let extra_y = rc.bottom - (WH * scale).round() as i32;
    let ready = PANEL.with(|state| {
        let mut state = state.try_borrow_mut().ok()?;
        let p = state.as_mut().filter(|p| p.hwnd == hwnd)?;
        let changed = (p.scale - scale).abs() >= 0.0001 || p.inset != inset || p.extra_y != extra_y;
        if changed {
            p.resize_controls(scale, inset, extra_y);
        }
        Some(changed)
    });
    if ready.is_none() {
        return;
    }
    if let Ok(button) = GetDlgItem(Some(hwnd), MAXIMIZE) {
        let name = loc::tr(if IsZoomed(hwnd).as_bool() {
            "Восстановить"
        } else {
            "Развернуть"
        });
        if window_text(button) != name {
            let _ = SetWindowTextW(button, &HSTRING::from(name));
        }
    }
    if ready == Some(true) && preview_ready() {
        let _ = RedrawWindow(Some(hwnd), None, None,
            RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN | RDW_NOERASE);
    }
}

#[test]
fn native_segment_edges_are_contiguous_across_window_and_dpi_scales() {
    for s in [0.61,728./926.,1.,1.25,1.5,1.75,2.] {
        for (x,w) in [(408,110),(518,111),(629,110),(739,111)] {
            let at=|n:i32|(n as f32*s).round() as i32;
            assert_eq!(at(x)+joined_width(x,w,s),at(x+w));
        }
    }
}
