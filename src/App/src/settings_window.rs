//! Transactional settings with two isolated live strip previews.
use crate::*;
use windows::core::PWSTR;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::{GetComboBoxInfo, COMBOBOXINFO,InitCommonControlsEx,INITCOMMONCONTROLSEX,ICC_BAR_CLASSES,TBM_SETPOS,TBM_SETRANGE,TBS_NOTICKS,TBS_NOTHUMB};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus};
use windows::Win32::UI::Shell::ShellExecuteW;

mod design;
mod font_removal;
mod full_download;
mod updates;
mod model_storage;
mod pack_contents;
mod model_progress;
mod footer;
mod sidebar;
use design::Icon;
mod draft;
mod changes;
mod pages;
mod connections;
mod transition;
mod layout;
mod live_resize;
mod list_scroll;
mod slider;
mod segments;
mod picker;
pub(crate) mod popup;
mod profiles;
mod finder;
mod context_help;
pub(crate) use draft::confirm_close;
use draft::*;
use pages::*;

const SONG_EDIT:i32=7116;
const SONG_LABEL:i32=7118;
const TOTAL_LABEL:i32=7119;
const LOGO:i32=7142;
const FEEDBACK:i32=7143;
const BROWSER_SETUP:i32=7144;
const DOMAINS:i32=7145;
const FONT_SITE:i32=7146;
const TRANSLATION_HEALTH:i32=7147;
const FEEDBACK_URL:Option<&str>=None;
const SIDE:i32=224;
const REPLAY_TIMING:i32=7121;
const TEXT_SLIDER:i32=7110;
const SIZE_VALUE:i32=7111;
const IMPORT_FONT:i32=7113;
const GAME_RESET:i32=7141;
const VERSIONS:i32=7114;
const FIND_VERSIONS:i32=7115;
const FIRST: i32 = 5000;
const MONITOR: i32 = 7000;
const RESYNC: i32 = 7090;
const WM_SYNC_CONTROLS: u32 = WM_APP + 10;
const IMPORT: i32 = 7002;
const RELOAD: i32 = 7004;
const FOLDER: i32 = 7005;
const CLOSE: i32 = 7006;
const APPLY_ALL: i32 = 7020;
const CANCEL_ALL: i32 = 7021;
const SECTION: i32 = 7023;
const DIFF: i32 = 7024;
const LINK_COVER:i32=7300;
const LINK_CLICK:i32=7301;
const LINK_WORD:i32=7302;
const LINK_FX:i32=7303;
const LINK_WIDGET:i32=7304;
const LINK_KARAOKE:i32=7305;
const NAV_BACK:i32=7306;
const COLOR_LINE:i32=7307;
const COLOR_WORD:i32=7308;
const COLOR_GLOW:i32=7330;
const COLOR_GRADIENT_FIRST:i32=7346;
const COLOR_GRADIENT_LAST:i32=7347;
// Negative native item data distinguish the swatches from positive font IDs.
const GRADIENT_ITEM_BASE:i64=1i64<<48;
fn gradient_item_data(mode:u32, custom:[u32;2])->isize {
    let [a,b]=crate::word_gradient::colors(mode,custom,None).map(|(r,g,b)|((r as i64)<<16)|((g as i64)<<8)|b as i64);
    (-(GRADIENT_ITEM_BASE+(a<<24)+b)) as isize
}
fn gradient_item_colors(data:isize)->Option<[Rgb;2]> {
    let packed=(data as i64).checked_neg()?.checked_sub(GRADIENT_ITEM_BASE)?;
    if !(0..(1i64<<48)).contains(&packed){return None}
    Some([crate::appearance::rgb((packed>>24) as u32),crate::appearance::rgb((packed&0xFFFFFF) as u32)])
}
const SEARCH:i32=7309;
const COLOR_TEXT:i32=7135;
const COLOR_START: i32 = 7007;
const COLOR_END: i32 = 7008;
const PREVIEW_APPEAR: i32 = 7010;
const PREVIEW_CHANGE: i32 = 7011;
const PREVIEW_IDLE: i32 = 7012;
const PREVIEW_PAUSE: i32 = 7015;
const CHECK_UPDATE:i32=7018;
const OBS_COPY:i32=7134;
const OBS_ERROR:&str="Не удалось настроить OBS. Проверьте доступность порта 17842 и сохранение настроек.";
const OBS_RIGHTS_TITLE:&str="OBS · Права на тексты";
const OBS_RIGHTS_ALERT:&str="Тексты доступны через LRCLIB. WaveBar не предоставляет лицензию на их публичный показ.";
const OBS_RIGHTS_ASK:&str="Spotify предназначен для личного использования; трансляция музыки может нарушать его правила. За наличие необходимых прав и соблюдение правил платформы отвечает пользователь. «Отмена» — OBS без текстов.";
const FONT_LICENSES: i32 = 7017;
const WIDTH: f32 = 1504.0;
const WH: f32 = 926.0;
const LEFT: i32 = 36;
const RIGHT: i32 = 654;
const COLUMN: i32 = 590;
const CONTENT_RIGHT: i32 = RIGHT + COLUMN;
const BODY_Y: i32 = 391;
const FOOTER_Y: i32 = 844;
// This is a rail control, above the footer (not a footer or page control).
const FEEDBACK_HEIGHT: i32 = 46;
const FEEDBACK_FOOTER_GAP: i32 = 9;
const PREVIEW_Y: i32 = 164;
const PREVIEW_H: i32 = 139;
const STATUS_INFO: i32 = 7131;
const MINIMIZE: i32 = 7132;
const MAXIMIZE: i32 = 7133;
const WM_LAYOUT: u32 = WM_APP + 12;
const CHOICE_START: i32 = 8000;
const DIFF_VIEW: i32 = 7130;

struct Binding {
    hwnd: HWND,
    field: Field,
    label: String,
    items: usize,
    check: bool,
    choices: Vec<(HWND, usize)>,
    segment: Option<segments::Segment>,
    caption: HWND,
    page: usize,
    value: usize,
}
impl Binding {
    fn is_combo(&self) -> bool { !self.check && self.choices.is_empty() }

    fn item_text(&self, index: usize) -> String {
        if self.choices.is_empty() { return combo_text(self.hwnd,index); }
        for &(hwnd,value) in &self.choices {
            if index == value { return window_text(hwnd); }
        }
        String::new()
    }
}

struct Panel {
    draft: Draft,
    diff: HWND,
    diff_text: String,
    diff_keys:Vec<ChangeId>,
    hwnd: HWND,
    page: u32,
    scale: f32,
    inset: i32,
    extra_y: i32,
    fonts: std::rc::Rc<layout::Fonts>,
    pages: Vec<Vec<HWND>>,
    common: Vec<HWND>,
    bounds: Vec<layout::Bounds>,
    pending_layout: [Option<std::rc::Rc<layout::Fonts>>; PAGES],
    visible_page: Option<usize>,
    building: Option<usize>,
    column: usize,
    expanded_card: bool,
    connection_help: bool,
    diff_open: bool,
    status_text: String,
    version_track:Option<lyrics::Track>,
    bindings: Vec<Binding>,
    monitor: String,
    all_monitors: bool,
    monitor_ids: Vec<String>,
    x_edit: HWND,
    offset_edit: HWND,
    edit_song:Option<u64>,
    status: HWND,
    preview: HWND,
    ui_theme: u32,
    // Locale of the native controls, not just the atomically selected locale.
    rendered_language:u32,
}
thread_local! { static PANEL:RefCell<Option<Panel>>=const {RefCell::new(None)}; }

fn current_displays() -> (String,bool) {
    APPS.with(|apps| {
        let apps=apps.borrow();
        let mut ids=apps.iter().filter(|a|a.set.layout.enabled).filter_map(|a|a.taskbar.as_ref());
        let first=ids.next().or_else(||apps.first()?.taskbar.as_ref());
        (first.map(|b|b.id.clone()).unwrap_or_default(), apps.len()>1 && apps.iter().all(|a|a.set.layout.enabled))
    })
}

fn select_displays(index:usize) {
    let Some((selected,all))=PANEL.with(|p| {
        let mut state=p.borrow_mut();
        let p=state.as_mut()?;
        let all=index==p.monitor_ids.len() && index>1;
        p.monitor=p.monitor_ids.get(if all {0} else {index})?.clone();
        p.all_monitors=all;
        Some((p.monitor.clone(),all))
    }) else {return;};
    with_all(|a| {
        let Some(bar)=a.taskbar.as_ref() else {return;};
        let enabled=all || bar.id==selected;
        #[cfg(not(test))]
        set_dword(&format!("{SKEY}\\Displays\\{}",bar.id),"Enabled",enabled as u32);
        if enabled==a.set.layout.enabled {return;}
        a.set.layout.enabled=enabled;
        a.editing=false;
        if !enabled {a.dismiss_card();a.hide_game_strip();}
        a.invalidate();
        a.update_text();
        a.place();
        a.update_anim_timer();
    });
    ACTIVE.with(|v|v.set(chosen_index()));
    refresh_lyrics_request();
    refresh_clock();
}

fn chosen_index() -> usize {
    let id = PANEL.with(|p| p.try_borrow().ok()?.as_ref().map(|p| p.monitor.clone())).unwrap_or_default();
    APPS.with(|apps| apps.try_borrow().ok()?.iter().position(|a| a.taskbar.as_ref().is_some_and(|b| b.id == id))).unwrap_or(0)
}
fn values() -> (Settings, bool) {
    let index = chosen_index();
    APPS.with(|apps| apps.try_borrow().ok()?.get(index).map(|a| (a.set, a.editing))).unwrap_or_default()
}
fn combo_text(hwnd: HWND, index: usize) -> String {
    unsafe {
        let len = send(hwnd, CB_GETLBTEXTLEN, WPARAM(index), LPARAM(0)).0;
        if !(0..4096).contains(&len) {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        send(hwnd, CB_GETLBTEXT, WPARAM(index), LPARAM(buf.as_mut_ptr() as isize));
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn inside(point: POINT, rect: RECT) -> bool {
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
}

/// The list is a separate popup window. Hit-test its actual client area, including scroll position.
fn hover_candidate(s: Settings) -> Option<HoverPreview> {
    unsafe {
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor).is_err() {
            return None;
        }
        PANEL.with(|panel| {
            let panel = panel.try_borrow().ok()?;
            let panel = panel.as_ref()?;
            if !IsWindowVisible(panel.hwnd).as_bool() || IsIconic(panel.hwnd).as_bool() {
                return None;
            }
            let make = |binding: usize, index: usize| -> Option<HoverPreview> {
                let b = &panel.bindings[binding];
                let (settings, kind) = option_preview(b.field, index, s)?;
                Some(HoverPreview { key: (binding, index), settings, kind })
            };
            for (binding, b) in
                panel.bindings.iter().enumerate().filter(|(_, b)| b.page == panel.page as usize && b.is_combo())
            {
                if send(b.hwnd, CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 == 0 {
                    continue;
                }
                let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
                if GetComboBoxInfo(b.hwnd, &mut info).is_err() {
                    return None;
                }
                let mut point = cursor;
                let _ = ScreenToClient(info.hwndList, &mut point);
                let mut client = RECT::default();
                let _ = GetClientRect(info.hwndList, &mut client);
                client.right-=list_scroll::visible_gutter(b.hwnd);
                if inside(point, client) {
                    if list_scroll::over_action(b.hwnd,point.x,point.y){return None}
                    // LB_ITEMFROMPOINT's high word distinguishes a real hit from the nearest item.
                    let packed = (point.x as u32 & 0xffff) | ((point.y as u32 & 0xffff) << 16);
                    let hit = send(info.hwndList, LB_ITEMFROMPOINT, WPARAM(0), LPARAM(packed as isize)).0 as u32;
                    let index = (hit & 0xffff) as usize;
                    if hit >> 16 == 0 && index < b.items {
                        return make(binding, index);
                    }
                }
                return None; // Never inspect controls hidden behind the open list.
            }
            None
        })
    }
}

fn update_hover_preview() {
    if DROPPED.with(|v| v.get().is_none()) {
        return;
    }
    let candidate = hover_candidate(draft_values().0);
    let theme = PANEL.with(|state| {
        let state=state.try_borrow().ok()?;
        let p=state.as_ref()?;
        let hovered=candidate.as_ref().filter(|h|p.bindings[h.key.0].field==Field::UiTheme);
        Some(hovered.map_or(p.ui_theme,|h|h.settings.ui_theme))
    });
    if let Some(theme)=theme {display_theme(theme);}
    PREVIEW.with(|preview| {
        if let Ok(mut preview) = preview.try_borrow_mut() {
            if let Some(preview) = preview.as_mut() {
                let old = preview.hover.as_ref().map(|h| (h.key, h.settings));
                let next = candidate.as_ref().map(|h| (h.key, h.settings));
                if old != next {
                    preview.hover = candidate;
                    preview.started = Instant::now();
                }
            }
        }
    });
}

impl Panel {
    fn px(&self, x: i32) -> i32 {
        (x as f32 * self.scale).round() as i32
    }
    fn control(&mut self, class: &str, text: &str, id: i32, x: i32, y: i32, w: i32, h: i32, style: u32) -> HWND {
        let page = self.building.expect("page control");
        let (column, row) = if page == 0 { (self.column, y) } else { page_position(page, y) };
        let origin = if column == 0 { LEFT } else { RIGHT };
        let (offset, width) = if class=="BUTTON" && x==28 && w==720 {
            (0,COLUMN)
        } else if x==350 && w==398 && id!=VERSIONS {
            let width=if page==0 {230} else {320};
            (COLUMN-width,width)
        } else if x==28 && w==310 {
            (0,if page==0 {350} else if page==WORDS as usize && y==240 {210} else {262})
        } else if x==28 && w>=840 {
            (0,COLUMN)
        } else if page==2 && y==212 {
            if x==350 {(270,155)} else {(435,155)}
        } else if (page==4 && matches!(id,COLOR_START|COLOR_END)) || (page==2 && matches!(id,COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST)) {
            (if matches!(id,COLOR_START|COLOR_GRADIENT_FIRST){270}else{436},154)
        } else {
            (((x-28) as f32 * COLUMN as f32 / 862.).round() as i32,
                (w as f32 * COLUMN as f32 / 862.).round() as i32)
        };
        let xx = origin + offset;
        if class=="EDIT" {
            // Leave room for the rounded field drawn by the panel. Keep the edit
            // itself native for the caret, selection, clipboard and keyboard.
            return self.raw_control(class,text,id,xx+12,BODY_Y+row+5,width-24,24,style & !WS_BORDER.0);
        }
        self.raw_control(class, text, id, xx, BODY_Y + row, width, h, style)
    }
    fn raw_control(&mut self, class: &str, text: &str, id: i32, x: i32, y: i32, w: i32, h: i32, style: u32) -> HWND {
        unsafe {
            let x=if (GROUP_START..GROUP_START+GROUPS.len() as i32).contains(&id)||matches!(id,FEEDBACK|LOGO|SEARCH|updates::NOTICE){x}else{x+SIDE};
            let joined = (CHOICE_START..CHOICE_START+4000).contains(&id) && h==41;
            let search_label = self.building.and_then(|_| finder::action_label(class,id,text)).map(str::to_owned);
            let footer = y >= FOOTER_Y;
            let xx = if matches!(id,MINIMIZE|MAXIMIZE|CLOSE) { self.inset*2 } else { self.inset };
            let window = CreateWindowExW(
                if loc::rtl() && class=="STATIC" && id!=SIZE_VALUE {WS_EX_RTLREADING|WS_EX_RIGHT} else if loc::rtl() && class!="EDIT" && id!=SIZE_VALUE {WS_EX_RTLREADING} else {WINDOW_EX_STYLE(0)},
                &HSTRING::from(class),
                &HSTRING::from(loc::tr(text)),
                WINDOW_STYLE(WS_CHILD.0 | WS_CLIPSIBLINGS.0 | if class=="COMBOBOX" {(style & !WS_VSCROLL.0)|CBS_NOINTEGRALHEIGHT as u32} else {style}),
                xx + self.px(x),
                self.px(y) + if footer {self.extra_y}else{0},
                if joined {layout::joined_width(x,w,self.scale)} else {self.px(w)},
                self.px(h),
                Some(self.hwnd),
                Some(HMENU(id as usize as *mut c_void)),
                None,
                None,
            )
            .unwrap_or_default();
            let combo_height = if class!="COMBOBOX" {0} else if id==profiles::SELECT {46} else if self.building==Some(0){41}else{34};
            self.bounds.push(layout::Bounds { hwnd:window, id, x, y, w, h, combo_height, search_label, joined, page:self.building });
            let handle = self.control_font(id);
            send(window, WM_SETFONT, WPARAM(handle.0 as usize), LPARAM(0));
            let dark = !appearance::palette(self.ui_theme).light;
            allow_window_dark(window, dark);
            let theme = if !dark {
                w!("Explorer")
            } else if class.eq_ignore_ascii_case("COMBOBOX") {
                w!("DarkMode_CFD")
            } else {
                w!("DarkMode_Explorer")
            };
            set_window_theme(window, theme.as_ptr(), std::ptr::null());
            if class=="BUTTON" {
                design::button(window);
            } else if class=="COMBOBOX" {
                let item_height = (self.px(combo_height) - 6).max(self.px(21));
                send(window,CB_SETITEMHEIGHT,WPARAM(usize::MAX),LPARAM(item_height as isize));
                design::skin(window,true);
                list_scroll::attach(window);
            } else if class=="STATIC" {
                design::skin(window,false);
            } else if id==TEXT_SLIDER {
                slider::attach(window);
            }
            match self.building {
                Some(i) => self.pages[i].push(window),
                None => self.common.push(window),
            }
            window
        }
    }
    fn label(&mut self, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.control("STATIC", text, 0, x, y, w, h, 0)
    }
    fn button(&mut self, text: &str, id: i32, x: i32, y: i32, w: i32) -> HWND {
        self.control("BUTTON", text, id, x, y, w, 32, WS_TABSTOP.0 | BS_OWNERDRAW as u32)
    }
    fn combo(&mut self, label: &str, y: i32, field: Field, items: &[&str]) {
        let caption = self.label(label, 28, y + if self.building==Some(0){8}else{4}, 310, 25);
        let id = FIRST + self.bindings.len() as i32;
        let hwnd = self.control(
            "COMBOBOX",
            "",
            id,
            350,
            y,
            398,
            284,
            WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32 | 0x0010 | 0x0200,
        );
        unsafe {
            for text in items {
                let text = HSTRING::from(loc::tr(text));
                send(hwnd, CB_ADDSTRING, WPARAM(0), LPARAM(text.as_ptr() as isize));
            }
        }
        self.bind(hwnd, label, field, items.len());
        self.bindings.last_mut().unwrap().caption = caption;
    }
    fn check(&mut self, text: &str, y: i32, field: Field) {
        let id = FIRST + self.bindings.len() as i32;
        let height=if self.building==Some(0){41}else{34};
        let hwnd = self.control("BUTTON", text, id, 28, y, 720, height, WS_TABSTOP.0 | BS_OWNERDRAW as u32);
        self.bind(hwnd, text, field, 0);
    }
    fn bind(&mut self, hwnd: HWND, title: &str, field: Field, items: usize) {
        let label = match field {
            Field::Fx(l, _) => format!("{} · {}",loc::tr(["Название", "Исполнитель", "Доп. строка"][l]),loc::tr(title)),
            _ => title.to_string(),
        };
        self.bindings.push(Binding {
            hwnd,
            field,
            label,
            items,
            check: items == 0,
            choices: Vec::new(),
            segment: None,
            caption: HWND::default(),
            page: self.building.unwrap(),
            value: 0,
        });
    }
    fn choices(&mut self, title: &str, y: i32, field: Field, items: &[(usize, &str)], tiles: bool) {
        let index = self.bindings.len();
        let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        let (column,y)=match self.building {Some(0)|None=>(self.column,y),Some(page)=>page_position(page,y)};
        let origin=if column==0 {LEFT}else{RIGHT};
        let (available,height,gap) = if tiles {(COLUMN,83,8)} else if field == Field::Shape {(442,41,0)} else {(230,41,0)};
        let x = COLUMN - available;
        if !tiles {
            self.raw_control("STATIC", title, 0, origin, BODY_Y+y+8, x-10, 25, 0);
        }
        let count = items.len() as i32;
        let mut choices=Vec::new();
        for (i,&(value,label)) in items.iter().enumerate() {
            let i=i as i32;
            let start=(available+gap)*i/count;
            let end=(available+gap)*(i+1)/count-gap;
            let hwnd=self.raw_control("BUTTON",label,CHOICE_START+index as i32*8+value as i32,
                origin+x+start,BODY_Y+y,end-start,height,style);
            choices.push((hwnd,value));
        }
        self.bindings.push(Binding {
            hwnd: choices[0].0, field, label: title.into(), items: items.len(),
            check: false, choices, segment: None, caption: HWND::default(), page: self.building.unwrap(), value: usize::MAX,
        });
    }

    fn build(&mut self, s: &Settings) {
        unsafe {
            for child in self.pages.drain(..).flatten().chain(self.common.drain(..)) {
                let _ = DestroyWindow(child);
            }
        }
        self.create_fonts();
        self.connection_help=false;
        self.pages = vec![Vec::new(); PAGES];
        self.bounds.clear();
        self.pending_layout.fill(None);
        self.visible_page = None;
        self.status_text.clear();
        self.bindings.clear();
        self.x_edit = HWND::default();
        self.offset_edit = HWND::default();
        self.building = None;
        let button_style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
        self.expanded_card = self.page==CARD;
        self.diff_open = false;
        for (title,id,x) in [("Свернуть",MINIMIZE,1136),("Развернуть",MAXIMIZE,1180),("Закрыть",CLOSE,1224)] {
            let title=if id==MAXIMIZE && unsafe{IsZoomed(self.hwnd).as_bool()} {"Восстановить"}else{title};
            self.raw_control("BUTTON",title,id,x,14,44,48,button_style);
        }
        // This space belongs to the rail on every page, even while previewing changes.
        self.raw_control("BUTTON","Проверить обновления",updates::NOTICE,12,
            FOOTER_Y-FEEDBACK_FOOTER_GAP-FEEDBACK_HEIGHT-10-60,200,60,button_style);
        self.raw_control("BUTTON","Обратная связь",FEEDBACK,12,
            FOOTER_Y-FEEDBACK_FOOTER_GAP-FEEDBACK_HEIGHT,200,FEEDBACK_HEIGHT,button_style);
        self.raw_control("BUTTON","WaveBar",LOGO,20,16,46,46,button_style);
        self.raw_control("BUTTON","Поиск    Ctrl + K",SEARCH,12,78,200,38,button_style);
        self.raw_control("BUTTON","← Назад",NAV_BACK,925,18,150,39,button_style);
        for i in RAIL_ORDER{
            let (name,members)=GROUPS[i];
            let y=GROUP_Y[i];
            self.raw_control("BUTTON",name,GROUP_START+i as i32,12,y,200,41,button_style);
            if members.len()<=1 {continue;}
            let mut start = LEFT;
            let budget = CONTENT_RIGHT-start;
            let widths = members.iter().map(|(_,title)| (mask_text_width(self.fonts.medium,loc::tr(title)) as f32/self.scale).ceil() as i32+16).collect::<Vec<_>>();
            let total = widths.iter().sum::<i32>() + (widths.len() as i32-1)*14;
            for (j,&(page,title)) in members.iter().enumerate() {
                let width=if total>budget { (budget+14)/members.len() as i32-14 } else { widths[j] };
                self.raw_control("BUTTON",title,100+page as i32,start,329,width,45,button_style);
                start+=width+14;
            }
        }
        profiles::build(self);
        finder::build(self);
        for page in 0..PAGES {
            self.building = Some(connections::page(page as u32) as usize);
            self.column = 0;
            self.build_page(page as u32, s);
            context_help::build(self,page as u32);
        }
        context_help::build_warnings(self);
        self.building = None;
        unsafe{connections::tab_order(self);}
        // End 12 DIP before the independent action cluster. Use the complete
        // width for metadata and preserve the readable track/artist when short.
        self.status = self.raw_control("STATIC","",STATUS_INFO,94,FOOTER_Y+5,769-12-94,72,0);
        self.raw_control("BUTTON","Изменения",DIFF_VIEW,769,FOOTER_Y+18,146,46,button_style);
        self.raw_control("BUTTON","Отменить всё",CANCEL_ALL,926,FOOTER_Y+18,145,46,button_style);
        self.raw_control("BUTTON","Применить всё",APPLY_ALL,1083,FOOTER_Y+18,161,46,button_style);
        self.preview = self.raw_control("NowPlayingPreview", "", 7200, LEFT, PREVIEW_Y, CONTENT_RIGHT - LEFT, PREVIEW_H, 0);
        for (i, (title, id)) in [
            ("Появление", PREVIEW_APPEAR), ("Смена трека", PREVIEW_CHANGE),
            ("Исчезновение", PREVIEW_IDLE), ("Пауза", PREVIEW_PAUSE),
        ].into_iter().enumerate() {
            self.raw_control("BUTTON", title, id, RIGHT + i as i32 * 147, FOOTER_Y - 49, 139, 30, button_style);
        }
        changes::build(self);
        for &child in &self.common {
            unsafe {
                let _ = ShowWindow(child, SW_SHOWNA);
            }
        }
        unsafe{updates::sync(self.hwnd);finder::close(self.hwnd);}
        self.show_page();
    }
    fn show_page(&mut self) {
        unsafe {
            self.ensure_page_layout();
            let mut batch=layout::Batch::default();
            let group = page_group(self.page);
            let show_form = !self.diff_open;
            for (other, (_, members)) in GROUPS.iter().enumerate() {
                for &(page, _) in *members {
                    if let Ok(button) = GetDlgItem(Some(self.hwnd), 100 + page as i32) {
                        let visible=show_form && other==group;
                        if !visible && GetFocus()==button {
                            if let Ok(rail)=GetDlgItem(Some(self.hwnd),GROUP_START+group as i32){
                                let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(rail));
                            }
                        }
                        batch.show(button,visible);
                    }
                }
            }
            for id in [PREVIEW_APPEAR, PREVIEW_CHANGE, PREVIEW_IDLE, PREVIEW_PAUSE] {
                if let Ok(button) = GetDlgItem(Some(self.hwnd), id) {
                    batch.show(button, self.page == TRANSITIONS && show_form);
                }
            }
            let mut rc=RECT::default();
            let _=GetClientRect(self.preview,&mut rc);
            let height=self.px(self.preview_height());
            if rc.bottom!=height {
                batch.place(self.preview,self.inset+self.px(SIDE+LEFT),self.px(PREVIEW_Y),self.px(CONTENT_RIGHT-LEFT),height);
            }
            changes::show(self,&mut batch);
            let next = show_form.then_some(self.page as usize);
            if self.visible_page != next {
                context_help::hide();
                if let Some(old) = self.visible_page {
                    // DeferWindowPos does not transfer focus off hidden controls.
                    if self.pages[old].contains(&GetFocus()) {
                        if let Ok(tab) = GetDlgItem(Some(self.hwnd), GROUP_START + group as i32) {
                            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(tab));
                        }
                    }
                    for &hwnd in &self.pages[old] { batch.show(hwnd, false); }
                }
                if let Some(page) = next {
                    for &hwnd in &self.pages[page] {
                        let id=GetDlgCtrlID(hwnd);
                        // Conditional indicators are made visible by refresh,
                        // not speculatively during the page layout.
                        batch.show(hwnd, !context_help::warning(id) && (id!=connections::BODY || self.connection_help));
                    }
                }
                self.visible_page = next;
            }
            batch.commit();
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }
}

fn close_overlay() {
    let hwnd = PANEL.with(|state| {
        let mut state = state.borrow_mut();
        let panel = state.as_mut()?;
        if !panel.diff_open { return None; }
        panel.diff_open = false;
        panel.expanded_card = panel.page==CARD;
        panel.show_page();
        Some((panel.hwnd,if panel.expanded_card {7}else{0}))
    });
    if let Some((hwnd,kind)) = hwnd {
        restart_preview(Some(kind));
        refresh();
        transition::repaint(hwnd);
    }
}

pub fn show_versions(main:HWND){
    show(main);
    if window().is_none(){return;}
    transition::switch(WORDS);
    if let Some(t)=crate::requested_track(){
        let (items,_,available)=lyrics::variants::menu(Some(&t));
        if available && items.len()<=1 {lyrics::variants::start(t);}
    }
    refresh();
}

pub fn check_updates_on_launch() { updates::launch(); }

pub fn show(main: HWND) {
    let existing = PANEL.with(|p| p.borrow().as_ref().map(|p| p.hwnd));
    if let Some(hwnd) = existing {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            transition::repaint(hwnd);
            updates::opened(hwnd);
        }
        return;
    }
    if let Some(hwnd) = create_panel(main) {
        unsafe {
            updates::restore_hidden(hwnd);
            SetTimer(Some(hwnd), 1, 1000, None);
            SetTimer(Some(hwnd), 2, 32, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            transition::repaint(hwnd);
            updates::opened(hwnd);
        }
        crate::refresh_clock();
    }
}

// SetWindowPos enforces the platform's minimum tracking size. Use the same
// effective dimensions for centering; otherwise a small monitor crops actions.
fn min_track_in_workarea(work:RECT)->(i32,i32){
    let aw=(work.right-work.left).max(1);let ah=(work.bottom-work.top).max(1);
    (1000.min(aw),616.min(ah))
}
fn fitted_initial_size(work:RECT,preferred:(i32,i32))->(i32,i32){
    let (mw,mh)=min_track_in_workarea(work);
    (preferred.0.clamp(mw,(work.right-work.left).max(1)),preferred.1.clamp(mh,(work.bottom-work.top).max(1)))
}

#[test]
fn initial_editor_size_honors_the_actual_tracking_bounds_before_centering(){
    for (width,height,preferred,expected) in [
        (800,600,(902,556),(800,600)),
        (900,640,(902,556),(900,616)),
        (1000,720,(984,606),(1000,616)),
        (1280,800,(1264,778),(1264,778)),
        (1920,1080,(1504,926),(1504,926)),
    ]{
        let work=RECT{left:-37,top:21,right:width-37,bottom:height+21};
        let (w,h)=fitted_initial_size(work,preferred);assert_eq!((w,h),expected);
        let x=work.left+(width-w)/2;let y=work.top+(height-h)/2;
        assert!(x>=work.left && y>=work.top && x+w<=work.right && y+h<=work.bottom);
    }
}

fn create_panel(main: HWND) -> Option<HWND> {
    unsafe {
        let _=InitCommonControlsEx(&INITCOMMONCONTROLSEX{dwSize:size_of::<INITCOMMONCONTROLSEX>() as u32,dwICC:ICC_BAR_CLASSES});
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style:CS_HREDRAW|CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            hIcon: app_icon(32),
            hIconSm: app_icon(16),
            lpszClassName: w!("NowPlayingSettings"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let preview_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style:CS_HREDRAW|CS_VREDRAW,
            lpfnWndProc: Some(preview_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("NowPlayingPreview"),
            ..Default::default()
        };
        RegisterClassExW(&preview_class);
        RegisterClassExW(&WNDCLASSEXW {
            lpszClassName:w!("WaveBarResize"),
            lpfnWndProc:Some(live_resize::proc),
            ..preview_class
        });
        let title = HSTRING::from(loc::title());
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_CONTROLPARENT | WS_EX_LAYERED,
            w!("NowPlayingSettings"),
            &title,
            WS_OVERLAPPED | WS_THICKFRAME | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH as i32,
            WH as i32,
            Some(main),
            None,
            Some(instance.into()),
            None,
        )
        .unwrap_or_default();
        if hwnd.0.is_null() {
            return None;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut mi);
        let work = mi.rcWork;
        let scale = (GetDpiForWindow(hwnd).max(96) as f32 / 96.0)
            .min((work.bottom - work.top - 16) as f32 / WH)
            .min((work.right - work.left - 16) as f32 / WIDTH)
            .max(0.6);
        let preferred=((WIDTH*scale).round() as i32,(WH*scale).round() as i32);
        let (w,h)=fitted_initial_size(work,preferred);
        let scale=if (w,h)==preferred{scale}else{(w as f32/WIDTH).min(h as f32/WH)};
        let _ = SetWindowPos(
            hwnd,
            None,
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // Keep one opaque redirected surface for the whole editor, including
        // while it is off-screen. Child controls paint into that same surface.
        if SetLayeredWindowAttributes(hwnd,COLORREF(0),255,LWA_ALPHA).is_err() {
            SetWindowLongW(hwnd,GWL_EXSTYLE,GetWindowLongW(hwnd,GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as i32));
        }
        let (id,all_monitors)=current_displays();
        let theme = values().0.ui_theme;
        UI_THEME.with(|v| v.set(theme));
        UI_SCALE.with(|v| v.set(scale));
        apply_window_theme(hwnd, theme);
        PANEL.with(|p| {
            *p.borrow_mut() = Some(Panel {
                draft: Draft::default(),
                diff: HWND::default(),
                diff_text: String::new(),
                diff_keys:Vec::new(),
                hwnd,
                page: 0,
                scale,
                inset:0,
                extra_y:0,
                fonts: Default::default(),
                pages: vec![Vec::new(); PAGES],
                common: Vec::new(),
                bounds: Vec::new(),
                pending_layout: Default::default(),
                visible_page: None,
                building: None,
                column: 0,
                expanded_card: false,
                connection_help: false,
                diff_open: false,
                status_text: String::new(),
                version_track:None,
                bindings: Vec::new(),
                monitor: id,
                all_monitors,
                monitor_ids: Vec::new(),
                x_edit: HWND::default(),
                offset_edit: HWND::default(),
                edit_song:None,
                status: HWND::default(),
                preview: HWND::default(),
                ui_theme: theme,
                rendered_language:loc::current(),
            })
        });
        rebuild();
        Some(hwnd)
    }
}

fn rebuild() {
    if DROPPED.with(|v| v.get().is_some()) {
        return;
    }
    let (settings, _) = values();
    let language=loc::current();
    UI_THEME.with(|v| v.set(settings.ui_theme));
    let hwnd = PANEL.with(|state| {
        let mut state = state.borrow_mut();
        let p = state.as_mut()?;
        p.ui_theme = settings.ui_theme;
        unsafe { let _=SetWindowTextW(p.hwnd,&HSTRING::from(loc::title())); }
        apply_window_theme(p.hwnd, settings.ui_theme);
        SWITCHES.with(|m|m.borrow_mut().clear());
        p.build(&settings);
        p.relabel_draft();
        p.rendered_language=language;
        Some(p.hwnd)
    });
    restart_preview(None);
    refresh();
    if let Some(hwnd) = hwnd {
        transition::repaint(hwnd);
    }
}

pub fn window() -> Option<HWND> {
    PANEL.with(|state| state.try_borrow().ok()?.as_ref().map(|p| p.hwnd))
}

pub fn translation_health_changed() {
    // Update only the model status and its bar, not a dropdown or player card.
    PANEL.with(|state| {
        let Ok(state)=state.try_borrow() else{return};
        let Some(panel)=state.as_ref() else{return};
        let (text,progress)=lyrics::translate::model_status();
        unsafe{
            if panel.page==MODELS_PAGE{model_storage::progress(panel.hwnd,progress);}
            if let Ok(label)=GetDlgItem(Some(panel.hwnd),TRANSLATION_HEALTH){
                if window_text(label)!=text{let _=SetWindowTextW(label,&HSTRING::from(text));}
            }
            if let Ok(bar)=GetDlgItem(Some(panel.hwnd),model_progress::BAR){model_progress::sync(bar,progress);}
        }
    });
}

pub fn is_open() -> bool {
    PANEL.with(|p| p.try_borrow().map(|p| p.is_some()).unwrap_or(true))
}

pub fn refresh() {
    if DROPPED.with(|v| v.get().is_some()) {
        return;
    }
    let Some(ids)=APPS.with(|apps|Some(apps.try_borrow().ok()?.iter().filter_map(|a|a.taskbar.as_ref().map(|b|b.id.clone())).collect::<Vec<_>>())) else {return};
    let changed = PANEL.with(|panel| {
        if let Ok(mut panel) = panel.try_borrow_mut() {
            if let Some(p) = panel.as_mut() {
                let current=current_displays();
                if p.monitor_ids != ids || p.monitor!=current.0 || p.all_monitors!=current.1 {
                    (p.monitor,p.all_monitors)=current;
                    return true;
                }
            }
        }
        false
    });
    if changed {
        rebuild();
        return;
    }
    let applied = values().0;
    let new_song=PANEL.with(|v|v.try_borrow_mut().ok().and_then(|mut p|p.as_mut().map(|p|p.track_changed(applied.song_key))).unwrap_or(false));
    let (s, editing) = draft_values();
    let theme_changed = PANEL.with(|p| {
        p.try_borrow().ok().and_then(|p| p.as_ref().map(|p| p.ui_theme != applied.ui_theme)).unwrap_or(false)
    });
    if theme_changed {
        rebuild();
        return;
    }
    let status = with_app(|a| {
        if !a.snap.has_session {
            return loc::tr("Музыка не играет. Для сравнения показан пример.").to_string();
        }
        let source:String = match &a.lookup {
            Some(lyrics::Lookup::Synced(l)) => {
                if l.has_words() && applied.lyric_timing() < 2 {
                    if let Some((_,id))=l.variant.rsplit_once("LRCLIB #"){
                        format!("Word Sync · LRCLIB #{id}")
                    }else{l.timing_label(applied.lyric_timing()).into()}
                } else {
                    format!("{} · {}", loc::tr(l.timing_label(applied.lyric_timing())), loc::source(&l.variant))
                }
            }
            Some(lyrics::Lookup::NotFound) if applied.local_only => "Нет локального текста".into(),
            Some(lyrics::Lookup::NotFound | lyrics::Lookup::Unsynced) => "Синхронные слова не найдены".into(),
            Some(lyrics::Lookup::Instrumental) => "без слов".into(),
            Some(lyrics::Lookup::Unavailable | lyrics::Lookup::RateLimited) => {
                "Сервис слов временно недоступен".into()
            }
            None => String::new(),
        };
        let title=a.snap.title.replace(['\r','\n']," ");
        let artist=a.snap.artist.replace(['\r','\n']," ");
        let short=title;
        if applied.text_mode==3 && applied.show_text && !source.is_empty() {format!("{short}\n{artist}\n{} · {} {:+} {}",loc::tr(&source),loc::tr("сдвиг"), applied.total_offset(),loc::tr("мс"))} else {format!("{short}\n{artist}")}
    })
    .unwrap_or_else(|| loc::tr("Мониторы ещё не найдены.").into());
    PANEL.with(|panel| {
        if let Ok(mut panel) = panel.try_borrow_mut() {
            if let Some(p) = panel.as_mut() {
                unsafe {
                    // While a list is open GetCurSel reports the item under the cursor, not the setting.
                    // Writing the stored value back at that moment is what made choices "teleport".
                    if p.bindings
                        .iter()
                        .any(|b| b.is_combo() && send(b.hwnd, CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 != 0)
                    {
                        return;
                    }
                    profiles::sync(p.hwnd,&s);
                    if p.page==WORDS {
                        if let Ok(box_hwnd)=GetDlgItem(Some(p.hwnd),VERSIONS){
                            let track=crate::requested_track();
                            let (mut entries,ix,available)=lyrics::variants::menu(track.as_ref());
                            for (_,title) in &mut entries{
                                if title.ends_with(" · сохранённая версия") {*title=title.replace("сохранённая версия",loc::tr("сохранённая версия"))}
                                else {*title=loc::tr(title).to_owned()}
                            }
                            if send(box_hwnd,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0==0 {
                                let rebuild=send(box_hwnd,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0!=entries.len() as isize ||
                                    entries.iter().enumerate().any(|(i,e)|combo_text(box_hwnd,i)!=e.1);
                                if rebuild {
                                    send(box_hwnd,CB_RESETCONTENT,WPARAM(0),LPARAM(0));
                                    for (id,label) in &entries {
                                        let msg=HSTRING::from(label.as_str());
                                        let at=send(box_hwnd,CB_ADDSTRING,WPARAM(0),LPARAM(msg.as_ptr() as isize));
                                        send(box_hwnd,CB_SETITEMDATA,WPARAM(at.0 as usize),LPARAM(*id as isize));
                                    }
                                }
                                p.version_track=track;
                                if send(box_hwnd,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0!=ix as isize {
                                    send(box_hwnd,CB_SETCURSEL,WPARAM(ix),LPARAM(0));
                                }
                                enable(box_hwnd,entries.len()>1 && available && !applied.local_only);
                                if let Ok(button)=GetDlgItem(Some(p.hwnd),FIND_VERSIONS){enable(button,available && !applied.local_only);}
                            }
                        }
                    }
                    if p.page==MODELS_PAGE {
                        pack_contents::refresh(p,s);
                        model_storage::refresh(p.hwnd);
                    }
                    if p.page==SOURCE_PAGE {connections::refresh(p,&s,&applied);}
                    if p.page==TIMING{
                        let has=applied.song_key.is_some();
                        let song_name=status.lines().take(2).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" — ");
                        let name=if has {&song_name}else{loc::tr("Нет текущей песни")};
                        let total=format!("{:+} {}   →   {:+} {}",applied.total_offset(),loc::tr("мс"),s.total_offset(),loc::tr("мс"));
                        for (id,text) in [(SONG_LABEL,name),(TOTAL_LABEL,total.as_str())]{
                            if let Ok(ctrl)=GetDlgItem(Some(p.hwnd),id){
                                if window_text(ctrl)!=text{let _=SetWindowTextW(ctrl,&HSTRING::from(text));}
                            }
                        }
                        for id in [SONG_EDIT,343,344,345,RESYNC]{
                            if let Ok(ctrl)=GetDlgItem(Some(p.hwnd),id){enable(ctrl,has);}
                        }
                        if let Ok(edit)=GetDlgItem(Some(p.hwnd),SONG_EDIT){
                            if (new_song||edit!=GetFocus()) && edit_number(edit)!=Some(s.song_offset){
                                let _=SetWindowTextW(edit,&HSTRING::from(s.song_offset.to_string()));
                            }
                        }
                    }
                    if p.page==2 {
                        if let Ok(slider)=GetDlgItem(Some(p.hwnd),TEXT_SLIDER) {
                            if send(slider,WM_USER,WPARAM(0),LPARAM(0)).0!=s.text_size as isize{
                                send(slider,TBM_SETPOS,WPARAM(1),LPARAM(s.text_size as isize));
                            }
                        }
                        if let Ok(label)=GetDlgItem(Some(p.hwnd),SIZE_VALUE){
                            let n=format!("{} / 10",s.text_size);
                            if window_text(label)!=n {let _=SetWindowTextW(label,&HSTRING::from(n));}
                        }
                    }
                    for binding in p.bindings.iter_mut().filter(|b| b.page == p.page as usize) {
                        let pending = p.draft.value(binding.field, &p.monitor);
                        let active=context_help::field_enabled(binding.field,&s);
                        if binding.field == Field::ManualWidth {
                            let show = (!s.auto_width || pending.is_some()) && !p.expanded_card && !p.diff_open;
                            set_visible(binding.hwnd, show);
                            if let Ok(help)=GetDlgItem(Some(p.hwnd),context_help::MANUAL){set_visible(help,show);}
                            if !binding.caption.0.is_null() { set_visible(binding.caption, show); }
                        }
                        if binding.field==Field::TextGradient {
                            let wanted=gradient_item_data(2,[s.gradient_first,s.gradient_last]);
                            if send(binding.hwnd,CB_GETITEMDATA,WPARAM(2),LPARAM(0)).0!=wanted {
                                send(binding.hwnd,CB_SETITEMDATA,WPARAM(2),LPARAM(wanted));
                                let _=InvalidateRect(Some(binding.hwnd),None,false);
                            }
                        }
                        enable(binding.hwnd,active);
                        for &(hwnd, _) in &binding.choices { enable(hwnd, active); }
                        let value = if binding.field==Field::Shape && !s.cover {3} else {pending.unwrap_or_else(|| binding.field.value(&s, editing)) as usize};
                        if binding.field==Field::Autostart {
                            let label=match (value!=0).then(crate::startup::approval) {
                                Some(crate::startup::Approval::Disabled)=>crate::startup::BLOCKED_LABEL,
                                Some(crate::startup::Approval::Unknown)=>crate::startup::CHECK_LABEL,
                                _=>"Запускать с Windows",
                            };
                            let label=loc::tr(label);
                            if window_text(binding.hwnd)!=label {
                                let _=SetWindowTextW(binding.hwnd,&HSTRING::from(label));
                                let _=InvalidateRect(Some(binding.hwnd),None,false);
                            }
                        }
                        if !binding.choices.is_empty() {
                            if binding.value != value {
                                binding.value = value;
                                binding.sync_segment();
                                for &(hwnd,_) in &binding.choices {
                                    let _=InvalidateRect(Some(hwnd),None,false);
                                }
                            }
                        } else if binding.check {
                            if binding.value != value {
                                binding.value = value;
                                let _ = InvalidateRect(Some(binding.hwnd), None, false);
                            }
                        } else if send(binding.hwnd, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 != value as isize {
                            send(binding.hwnd, CB_SETCURSEL, WPARAM(value), LPARAM(0));
                        }
                    }
                    for (id, on) in [
                        (APPLY_ALL, !p.draft.is_empty()),
                        (CANCEL_ALL, !p.draft.is_empty()),
                    ] {
                        if let Ok(button) = GetDlgItem(Some(p.hwnd), id) {
                            enable(button, on);
                        }
                    }
                    for (id, label, rgb) in
                        [(COLOR_LINE,"Цвет строки",s.line_rgb),(COLOR_WORD,"Активное слово",s.word_rgb),(COLOR_GLOW,"Свой цвет свечения",s.text_glow_rgb),(COLOR_TEXT,"Выбрать цвет",s.text_rgb),(COLOR_START, "Начало", s.custom_color), (COLOR_END, "Конец", s.custom_color_end),
                         (COLOR_GRADIENT_FIRST,"Первый цвет градиента",s.gradient_first),(COLOR_GRADIENT_LAST,"Второй цвет градиента",s.gradient_last)]
                    {
                        if let Ok(button) = GetDlgItem(Some(p.hwnd), id) {
                            if id==COLOR_GLOW{
                                // Keep this row reserved; toggling modes never moves a neighbour.
                                let custom=s.text_glow&&s.text_glow_mode==2;
                                set_visible(button,p.page==KARAOKE&&custom&&!p.diff_open);
                                enable(button,custom);
                            } else if matches!(id,COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST){
                                enable(button,s.text_gradient==2);
                            } else if matches!(id,COLOR_LINE|COLOR_WORD){
                                set_visible(button,p.page==13 && s.ink_mode==4 && s.lyric_style==4 && !p.diff_open);
                                enable(button,s.expression!=0);
                            }
                            let name = format!("{}  #{rgb:06X}",loc::tr(label));
                            if window_text(button) != name {
                                let _ = SetWindowTextW(button, &HSTRING::from(name));
                            }
                        }
                    }
                    context_help::refresh_warnings(p,&s,&applied);
                    if let Ok(button) = GetDlgItem(Some(p.hwnd), DIFF_VIEW) {
                        let label = format!("{} · {}", loc::tr("Изменения"), p.draft.count());
                        if window_text(button) != label { let _ = SetWindowTextW(button, &HSTRING::from(label)); }
                    }
                    changes::sync(p);
                    let status=if matches!(p.page,WORDS|TIMING|TRANSLATION|MODELS_PAGE) {status}
                        else {status.splitn(3,'\n').take(2).collect::<Vec<_>>().join("\n")};
                    if p.status_text != status {
                        let _ = SetWindowTextW(p.status, &HSTRING::from(status.as_str()));
                        p.status_text = status;
                        let rect = RECT { left:p.inset+p.px(SIDE+LEFT),top:p.px(FOOTER_Y)+p.extra_y,right:p.inset+p.px(SIDE+920),bottom:p.px(FOOTER_Y + 78)+p.extra_y };
                        let _ = InvalidateRect(Some(p.hwnd), Some(&rect), false);
                    }
                    let focus = GetFocus();
                    for (edit, value) in [(p.x_edit, placement::display_x(s.layout.x)), (p.offset_edit, s.lyrics_offset)] {
                        if !edit.0.is_null() && edit != focus && edit_number(edit) != Some(value) {
                            let _ = SetWindowTextW(edit, &HSTRING::from(value.to_string()));
                        }
                    }
                }
            }
        }
    });
}

unsafe fn set_visible(hwnd:HWND,visible:bool) {
    if (GetWindowLongW(hwnd,GWL_STYLE) as u32 & WS_VISIBLE.0 !=0)!=visible {
        let _=ShowWindow(hwnd, if visible {SW_SHOWNA} else {SW_HIDE});
    }
}

unsafe fn enable(hwnd: HWND, on: bool) {
    if (GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_DISABLED.0 == 0) != on {
        let _ = EnableWindow(hwnd, on);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn edit_number(hwnd: HWND) -> Option<i32> {
    unsafe {
        let mut buf = [0u16; 64];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize]).trim().parse().ok()
    }
}
pub(crate) fn confirm_network_fallback(hwnd: HWND)->bool {
    unsafe{popup::translation_fallback(hwnd)}
}

pub(crate) fn network_choice_failed(hwnd:HWND){message(hwnd,crate::translation_consent::SAVE_FAILED);}

fn ask_obs_rights(hwnd:HWND)->bool {
    unsafe {popup::confirm_obs_rights(hwnd,loc::tr(OBS_RIGHTS_TITLE),loc::tr(OBS_RIGHTS_ALERT),loc::tr(OBS_RIGHTS_ASK))}
}

fn message(hwnd: HWND, text: &str) {
    unsafe {
        popup::info(hwnd,DISPLAY_RELEASE_NAME,loc::tr(text));
    }
}

fn import_typeface(hwnd:HWND) {
    let mut name=vec![0u16;32768];
    let filter:Vec<u16>=format!("{} (TTF, OTF, TTC, OTC, WOFF, WOFF2)\0*.ttf;*.otf;*.ttc;*.otc;*.woff;*.woff2\0\0",loc::tr("Шрифты")).encode_utf16().collect();
    let mut dialog=OPENFILENAMEW{
        lStructSize:size_of::<OPENFILENAMEW>() as u32,hwndOwner:hwnd,
        lpstrFilter:PCWSTR(filter.as_ptr()),lpstrFile:PWSTR(name.as_mut_ptr()),nMaxFile:name.len() as u32,
        Flags:OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR,..Default::default()
    };
    if unsafe{GetOpenFileNameW(&mut dialog)}.as_bool(){
        let end=name.iter().position(|v|*v==0).unwrap_or(name.len());
        let path=std::path::PathBuf::from(String::from_utf16_lossy(&name[..end]));
        match text_fonts::import(&path) {
            Ok(id)=>{rebuild();stage(Field::Font,text_fonts::index(id) as i32);restart_preview(Some(0));refresh();}
            Err(err)=>message(hwnd,&err),
        }
    }
}

pub(crate) fn import_for_card(main: HWND) {
    import_lyrics(window().unwrap_or(main), false);
}

pub(crate) fn song_offset_saved(song: u64, value: i32) {
    let (mut now, editing) = values();
    PANEL.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else { return };
        let Some(p) = state.as_mut() else { return };
        if now.song_key != Some(song) || p.edit_song != Some(song) { return; }
        if let Some(pending) = p.draft.value(Field::SongOffset, "") {
            now.song_offset = value;
            p.stage(Field::SongOffset, pending, &p.monitor.clone(), (now, editing));
        }
    });
    refresh();
}

fn import_file(hwnd: HWND) {
    import_lyrics(hwnd, true);
}

fn import_lyrics(hwnd: HWND, from_settings: bool) {
    let Some(mut track) = crate::requested_track() else {
        message(hwnd, "Нужен текущий трек с известной длительностью.");
        return;
    };
    if from_settings {
        track.priority = preferred_text(&draft_values().0);
    }
    let mut name = vec![0u16; 32768];
    let filter: Vec<u16> =
        format!("{} (*.lrc;*.srt)\0*.lrc;*.srt\0{}\0*.*\0\0",loc::tr("Синхронные тексты"),loc::tr("Все файлы")).encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        let end = name.iter().position(|x| *x == 0).unwrap_or(name.len());
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&name[..end]));
        match crate::lyric_languages::import(&track, &path) {
            Ok(()) => {
                if from_settings {
                    stage(Field::Text, 4);
                }
                crate::reload_lyrics();
                message(hwnd, if from_settings {
                    "Файл сохранён. Если в черновике изменён режим виджета или язык, нажмите «Применить всё»."
                } else {
                    "Локальный текст загружен."
                });
            }
            Err(error) => message(hwnd, &error),
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| proc_inner(hwnd, msg, wp, lp))
}

unsafe fn proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    super::invalidate_system_theme(msg);
    if matches!(msg,WM_MOVE|WM_SIZE|WM_CLOSE|WM_DESTROY|WM_DPICHANGED|WM_SHOWWINDOW) || (msg==WM_ACTIVATE && wp.0&0xffff==0) { context_help::hide(); }
    if matches!(msg,WM_SIZE|WM_DESTROY|WM_CLOSE|WM_DPICHANGED|WM_SETTINGCHANGE) {transition::cancel(hwnd);}
    if matches!(msg, WM_TIMER | WM_COMMAND | WM_HSCROLL | WM_SETTINGCHANGE | WM_SYNC_CONTROLS)
        && PANEL.with(|v| v.try_borrow_mut().is_err()) {
        return LRESULT(0);
    }
    match msg {
        WM_DPICHANGED if lp.0!=0 && !IsZoomed(hwnd).as_bool() => {
            let suggest=&*(lp.0 as *const RECT);
            let mut mi=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
            if GetMonitorInfoW(MonitorFromRect(suggest,MONITOR_DEFAULTTONEAREST),&mut mi).as_bool(){
                let work=mi.rcWork;
                let scale=((wp.0&0xffff) as f32/96.).min((work.right-work.left-16) as f32/WIDTH)
                    .min((work.bottom-work.top-16) as f32/WH).max(0.5);
                let (w,h)=((WIDTH*scale).round() as i32,(WH*scale).round() as i32);
                let _=SetWindowPos(hwnd,None,suggest.left.min(work.right-w).max(work.left),
                    suggest.top.min(work.bottom-h).max(work.top),w,h,SWP_NOZORDER|SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        // Keep a native system menu, window title, drag, double click, Alt+F4 and
        // minimize/maximize behaviour, with a single custom navigation bar.
        // Old non-client pixels do not describe the custom title bar after
        // minimize, maximize, or a move between differently scaled monitors.
        WM_NCCALCSIZE if wp.0!=0 => LRESULT(WVR_REDRAW as isize),
        WM_NCCALCSIZE => LRESULT(0),
        WM_NCHITTEST => {
            let mut pt=POINT{x:lp.0 as i16 as i32,y:(lp.0>>16) as i16 as i32};
            let _=ScreenToClient(hwnd,&mut pt);
            let mut r=RECT::default();
            let _=GetClientRect(hwnd,&mut r);
            if !IsZoomed(hwnd).as_bool(){
                if let Some(edge)=resize_edge(pt,r){return LRESULT(edge as isize);}
            }
            let top=UI_SCALE.with(|v|(76.0*v.get()).round() as i32);
            let child=ChildWindowFromPointEx(hwnd,pt,CWP_SKIPINVISIBLE|CWP_SKIPTRANSPARENT);
            LRESULT(if pt.y>=0 && pt.y<top && (child==hwnd||child.0.is_null()) { HTCAPTION }else{HTCLIENT} as isize)
        }
        WM_GETMINMAXINFO if lp.0!=0 => {
            let info=&mut *(lp.0 as *mut MINMAXINFO);
            let mut m=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
            if GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&mut m).as_bool() {
                let w=m.rcWork;
                let (mw,mh)=min_track_in_workarea(w);
                info.ptMinTrackSize=POINT{x:mw,y:mh};
                info.ptMaxPosition=POINT{x:w.left-m.rcMonitor.left,y:w.top-m.rcMonitor.top};
                info.ptMaxSize=POINT{x:w.right-w.left,y:w.bottom-w.top};
            }
            LRESULT(0)
        }
        WM_SHOWWINDOW if wp.0!=0 => {
            let _=PostMessageW(Some(hwnd),WM_LAYOUT,WPARAM(0),LPARAM(0));
            DefWindowProcW(hwnd,msg,wp,lp)
        }
        WM_SIZING => {
            live_resize::begin(hwnd);
            DefWindowProcW(hwnd,msg,wp,lp)
        }
        WM_EXITSIZEMOVE if live_resize::active(hwnd) => {
            live_resize::end(hwnd);
            layout::resize(hwnd);
            transition::repaint(hwnd);
            DefWindowProcW(hwnd,msg,wp,lp)
        }
        WM_EXITSIZEMOVE | WM_DWMCOMPOSITIONCHANGED => {
            let _=PostMessageW(Some(hwnd),WM_LAYOUT,WPARAM(0),LPARAM(0));
            DefWindowProcW(hwnd,msg,wp,lp)
        }
        WM_SIZE if wp.0!=SIZE_MINIMIZED as usize => {
            if !live_resize::resize(hwnd){layout::resize(hwnd);}
            LRESULT(0)
        }
        WM_LAYOUT => {
            if !live_resize::active(hwnd) {
                if wp.0 != 0 {
                    transition::repaint(hwnd);
                } else {
                    layout::resize(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_panel(hwnd);
            LRESULT(0)
        }
        model_storage::RESULT=>{model_storage::finish(hwnd,wp.0); LRESULT(0)}
        full_download::RESULT => {full_download::finish(hwnd,wp.0); LRESULT(0)}
        WM_SYNC_CONTROLS => {
            // A language Apply can arrive before native CBN_CLOSEUP. The
            // unsafe synchronous rebuild was deliberately deferred while the
            // list was open. Consume that mismatch only on this posted close
            // refresh, after the actual matching dropdown is no longer live.
            let pending=!DROPPED.with(|v|v.get().is_some())&&PANEL.with(|v|v.borrow().as_ref().is_some_and(|p|p.rendered_language!=loc::current()));
            if pending {rebuild();}else{refresh();}
            LRESULT(0)
        }
        WM_DRAWITEM => {
            if !sidebar::coalesce(lp){draw_control(lp);}
            LRESULT(1)
        }
        WM_MEASUREITEM => {
            let m = &mut *(lp.0 as *mut MeasureItem);
            let row = if m.control_type==3 { list_scroll::ROW_DIP } else { 27 };
            m.item_height = UI_SCALE.with(|v| (row as f32 * v.get()).round() as u32);
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = HDC(wp.0 as *mut c_void);
            let p = ui_palette();
            let footer_status = PANEL.with(|state| state.try_borrow().ok()
                .and_then(|state| state.as_ref().map(|panel| panel.status == HWND(lp.0 as *mut c_void))).unwrap_or(false));
            let bg = if msg==WM_CTLCOLORLISTBOX { list_scroll::surface_color(p) }
                else if footer_status || msg==WM_CTLCOLOREDIT { p.surface } else { p.bg };
            SetBkMode(dc, TRANSPARENT);
            SetBkColor(dc, color(bg));
            let heading = lp.0 != 0 && GetDlgCtrlID(HWND(lp.0 as *mut c_void)) == SECTION;
            SetTextColor(
                dc,
                color(if heading {
                    p.text
                } else if msg == WM_CTLCOLORSTATIC {
                    mix(p.muted, p.text, 0.6)
                } else {
                    p.text
                }),
            );
            // The owner-drawn button supplies its own opaque background.
            if msg==WM_CTLCOLORBTN {return LRESULT(GetStockObject(NULL_BRUSH).0 as isize);}
            SetDCBrushColor(dc, color(bg));
            LRESULT(GetStockObject(DC_BRUSH).0 as isize)
        }
        crate::web_music::SETUP_DONE => {
            crate::web_music::setup_result(hwnd, wp, lp);
            LRESULT(0)
        }
        WM_HSCROLL if lp.0!=0 => {
            if let Ok(slider)=GetDlgItem(Some(hwnd),TEXT_SLIDER){
                if slider.0 as isize==lp.0 {
                    let pos=send(slider,WM_USER,WPARAM(0),LPARAM(0)).0 as i32;
                    stage(Field::Size,pos.clamp(1,10));
                    // Avoid re-laying out the entire page on each pointer step.
                    if let Ok(label)=GetDlgItem(Some(hwnd),SIZE_VALUE){
                        let _=SetWindowTextW(label,&HSTRING::from(format!("{} / 10",pos)));
                    }
                    if SetTimer(Some(hwnd),0x5757,85,None)==0 {refresh();}
                    PANEL.with(|state|if let Some(panel)=state.borrow().as_ref(){
                        let _=InvalidateRect(Some(panel.preview),None,false);
                    });
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xffff) as i32;
            let event = (wp.0 >> 16) & 0xffff;
            if event==0 && context_help::command(hwnd,id){return LRESULT(0);}
            if finder::command(hwnd,id,event){return LRESULT(0);}
            if event==0 && model_storage::command(hwnd,id){return LRESULT(0);}
            if id==full_download::BUTTON {
                if event==0 {full_download::start(hwnd);}
                return LRESULT(0);
            }
            if id==MINIMIZE || id==MAXIMIZE {
                let cmd=if id==MINIMIZE { SC_MINIMIZE } else if IsZoomed(hwnd).as_bool() { SC_RESTORE } else { SC_MAXIMIZE };
                let _=PostMessageW(Some(hwnd),WM_SYSCOMMAND,WPARAM(cmd as usize),LPARAM(0));
                return LRESULT(0);
            }
            if (GROUP_START..GROUP_START + GROUPS.len() as i32).contains(&id) {
                finder::clear();finder::close(hwnd);
                let group = (id - GROUP_START) as usize;
                let page=PANEL.with(|p|p.borrow().as_ref().map(|p|p.page)).unwrap_or(0);
                transition::select(if page_group(page)==group {page}else{GROUPS[group].1[0].0});
                return LRESULT(0);
            }
            if (101..100 + PAGES as i32).contains(&id) && id!=100+CARD as i32 {
                let dest=(id-100) as u32;
                let current=PANEL.with(|p|p.borrow().as_ref().is_some_and(|p|p.page==dest && !p.diff_open));
                if !current{transition::select(dest);}
                return LRESULT(0);
            }
            if [PREVIEW_APPEAR, PREVIEW_CHANGE, PREVIEW_IDLE, PREVIEW_PAUSE]
                .contains(&id)
            {
                let kind = match id {
                    PREVIEW_APPEAR => Some(1),
                    PREVIEW_CHANGE => Some(2),
                    PREVIEW_IDLE => Some(3),
                    PREVIEW_PAUSE => Some(4),
                    _ => None,
                };
                restart_preview(kind);
                return LRESULT(0);
            }
            if id==FIND_VERSIONS {
                if let Some(t)=crate::requested_track(){lyrics::variants::start(t);refresh();}
                return LRESULT(0);
            }
            if id==GAME_RESET {
                let (all,id)=PANEL.with(|state|state.borrow().as_ref().map(|p|(p.all_monitors,p.monitor.clone())).unwrap_or_default());
                with_all(|a|if all || a.taskbar.as_ref().is_some_and(|b|b.id==id){
                    a.set.layout.game_pos=None;
                    a.save_game_position();
                    a.place();
                });
                return LRESULT(0);
            }
            if id==IMPORT_FONT {import_typeface(hwnd);return LRESULT(0);}
            if id==connections::HELP {connections::toggle(hwnd);return LRESULT(0);}
            if id==OBS_COPY {
                if let Some(main)=with_app(|a|a.set.obs.then_some(a.main)).flatten() {
                    if !obs::configure(main,true) {message(hwnd,OBS_ERROR);}
                    else if let Some(url)=obs::url() {
                        // A restored OBS session begins metadata-only. Copy
                        // link is an explicit opportunity to acknowledge the notice.
                        if obs::notice_pending(){obs::acknowledge_notice(ask_obs_rights(hwnd));}
                        if clipboard::copy_text(hwnd,&url).is_ok() {
                            message(hwnd,"Ссылка скопирована. В OBS добавьте источник «Браузер», вставьте ссылку и задайте размер 1000 × 96.");
                        } else { message(hwnd,"Не удалось скопировать ссылку. Попробуйте ещё раз."); }
                    }
                }
                return LRESULT(0);
            }
            if id==updates::history::ID {
                if event == BN_CLICKED as usize {updates::history::show(hwnd);}
                return LRESULT(0);
            }
            if id==CHECK_UPDATE || id==updates::NOTICE {
                if event == BN_CLICKED as usize {
                    if id==CHECK_UPDATE { updates::manual(hwnd); } else { updates::activate(hwnd); }
                }
                return LRESULT(0);
            }
            if id == FONT_LICENSES {
                match text_fonts::write_licenses() {
                    Ok(path) => {
                        ShellExecuteW(
                            Some(hwnd),
                            w!("open"),
                            &HSTRING::from(path.to_string_lossy().as_ref()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                    Err(error) => message(hwnd, &format!("{} · {error}",loc::tr("Не удалось открыть лицензии"))),
                }
                return LRESULT(0);
            }
            if matches!(id,COLOR_START|COLOR_END|COLOR_TEXT|COLOR_LINE|COLOR_WORD|COLOR_GLOW|COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST) {
                choose_color(hwnd,id);
                return LRESULT(0);
            }
            if id == DIFF_VIEW {
                transition::cancel(hwnd);
                let kind=PANEL.with(|state| {
                    let mut state=state.borrow_mut();let panel=state.as_mut()?;
                    panel.diff_open = !panel.diff_open;
                    panel.expanded_card = panel.page==CARD && !panel.diff_open;
                    panel.show_page();
                    Some(if panel.expanded_card {7}else{0})
                }).unwrap_or(0);
                restart_preview(Some(kind));
                refresh();
                transition::repaint(hwnd);
                return LRESULT(0);
            }
            if changes::command(hwnd,id,event) { return LRESULT(0); }
            if id==LOGO {return LRESULT(0);}
            if id==DOMAINS || id==BROWSER_SETUP {crate::web_music::setup(hwnd,id==DOMAINS);return LRESULT(0);}
            if id==FONT_SITE || id==FEEDBACK {
                if let Some(url)=if id==FONT_SITE {Some("https://fonts.google.com/?subset=cyrillic")}else{FEEDBACK_URL} {
                    ShellExecuteW(Some(hwnd),w!("open"),&HSTRING::from(url),None,None,SW_SHOWNORMAL);
                }else{message(hwnd,"Обратная связь пока не подключена.");}
                return LRESULT(0);
            }
            if id==REPLAY_TIMING {restart_preview(Some(6));return LRESULT(0);}
            if matches!(id,7100 | 7101 | SONG_EDIT) {
                if event==EN_SETFOCUS as usize || event==EN_KILLFOCUS as usize {
                    let _=InvalidateRect(Some(hwnd),None,false);
                }
                if event == EN_CHANGE as usize && lp.0 != 0 && PANEL.with(|p| p.try_borrow().is_ok()) {
                    let edit = HWND(lp.0 as *mut c_void);
                    let saved = values().0;
                    let current = edit_number(edit);
                    if id==SONG_EDIT {
                        stage(Field::SongOffset,current.unwrap_or(saved.song_offset).clamp(-10000,10000));
                    } else if id == 7100 {
                        stage(Field::X, current.map(placement::stored_x).unwrap_or(saved.layout.x));
                    } else {
                        stage(Field::Offset, current.unwrap_or(saved.lyrics_offset).clamp(-10000, 10000));
                    }
                    refresh();
                }
                return LRESULT(0);
            }
            if id == 21 || id == 218 {
                reset(id == 218);
                restart_preview(None);
                refresh();
                return LRESULT(0);
            }
            if id == APPLY_ALL {
                commit();
                return LRESULT(0);
            }
            if id == CANCEL_ALL {
                PANEL.with(|v| {
                    if let Some(p) = v.borrow_mut().as_mut() {
                        p.draft = Draft::default();
                    }
                });
                restart_preview(None);
                refresh();
                return LRESULT(0);
            }
            if id == CLOSE || id == 2 {
                if confirm_close(hwnd) {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            const SELENDOK: usize = 9; // CBN_SELENDOK
            if (id==VERSIONS || id == MONITOR || id == profiles::SELECT || (FIRST..FIRST + 500).contains(&id)) && lp.0 != 0 {
                let control = HWND(lp.0 as *mut c_void);
                if event == CBN_DROPDOWN as usize {
                    CANCELED_OPTION.with(|v|v.set(None));
                    OPEN_INDEX.with(|v|v.set(send(control,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0));
                    DROPPED.with(|v| v.set(Some(control)));
                    let _=InvalidateRect(Some(control),None,false);
                    return LRESULT(0);
                }
                if event == CBN_SELENDCANCEL as usize {
                    if DROPPED.with(|v|v.get())==Some(control) {
                        CANCELED_OPTION.with(|v|v.set(Some((control,OPEN_INDEX.with(|i|i.get())))));
                    }
                    restart_preview(None);
                    return LRESULT(0);
                }
                if event == CBN_CLOSEUP as usize {
                    // A late close from A must not clear B's newly opened
                    // session/initial selection during a rapid focus transfer.
                    if DROPPED.with(|v|v.get().is_some_and(|open|open!=control)){
                        let _=InvalidateRect(Some(control),None,false);
                        return LRESULT(0);
                    }
                    DROPPED.with(|v| v.set(None));
                    if let Some((_,index))=CANCELED_OPTION.with(|v|v.take()).filter(|p|p.0==control) {
                        restore_combo_choice(control,index);
                    }
                    let _=InvalidateRect(Some(control),None,false);
                    display_theme(values().0.ui_theme);
                    restart_preview(None);
                    let _ = PostMessageW(Some(hwnd), WM_SYNC_CONTROLS, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
            }
            let dropped = (id == MONITOR || id >= FIRST)
                && lp.0 != 0
                && send(HWND(lp.0 as *mut c_void), CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 != 0;
            // Choices are applied when the list closes (or on a keyboard change of a closed box), not while it is browsed.
            if event == CBN_SELCHANGE as usize
                && (dropped || DROPPED.with(|v| v.get() == Some(HWND(lp.0 as *mut c_void))))
            {
                return LRESULT(0);
            }
            if event != BN_CLICKED as usize && event != CBN_SELCHANGE as usize && event != SELENDOK {
                return LRESULT(0);
            }
            if profiles::handle(hwnd, id, event) { return LRESULT(0); }
            if id==VERSIONS && (event==SELENDOK || event==CBN_SELCHANGE as usize){
                let track=PANEL.with(|p|p.borrow().as_ref()?.version_track.clone());
                if let Some(t)=track.filter(|t|Some(t)==crate::requested_track().as_ref()){
                    if let Ok(list)=GetDlgItem(Some(hwnd),VERSIONS) {
                        let ix=send(list,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
                        if ix>=0 {
                            let id=send(list,CB_GETITEMDATA,WPARAM(ix as usize),LPARAM(0)).0 as u32;
                            if id!=lyrics::variants::selected(&t) && lyrics::variants::choose(&t,id){
                                crate::reload_lyrics();
                            }
                        }
                    }
                }
                refresh();return LRESULT(0);
            }
            let index = chosen_index();
            ACTIVE.with(|v| v.set(index));
            if id == MONITOR && (event == CBN_SELCHANGE as usize || event == SELENDOK) {
                let selected = send(HWND(lp.0 as *mut c_void), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
                select_displays(selected);
                restart_preview(None);
                refresh();
                return LRESULT(0);
            }
            if id == IMPORT {
                import_file(hwnd);
                refresh();
                return LRESULT(0);
            }
            if id == RELOAD {
                crate::reload_lyrics();
                refresh();
                return LRESULT(0);
            }
            if id == RESYNC {
                with_app(|app| app.send(Cmd::Resync));
                return LRESULT(0);
            }
            if id == FOLDER {
                let dir = crate::lyric_languages::directory();
                match std::fs::create_dir_all(&dir) {
                    Ok(()) => {
                        ShellExecuteW(
                            Some(hwnd),
                            w!("open"),
                            &HSTRING::from(dir.to_string_lossy().as_ref()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                    Err(e) => message(hwnd, &e.to_string()),
                }
                return LRESULT(0);
            }
            if (CHOICE_START..CHOICE_START + 4000).contains(&id) && event == BN_CLICKED as usize {
                let index = ((id - CHOICE_START) / 8) as usize;
                let value = ((id - CHOICE_START) % 8) as usize;
                let field = PANEL.with(|state| {
                    let state = state.borrow();
                    let b = state.as_ref()?.bindings.get(index)?;
                    b.choices.iter().any(|(_, v)| *v == value).then_some(b.field)
                });
                if let Some(field) = field {
                    if field==Field::Shape {
                        stage(Field::Cover,i32::from(value!=3));
                        if value!=3 {stage(Field::Shape,value as i32);}
                    }else{stage(field, value as i32);}
                    restart_preview(Some(field.kind()));
                    refresh();
                }
                return LRESULT(0);
            }
            if (FIRST..FIRST + 500).contains(&id) {
                let choice = PANEL.with(|v| {
                    let panel = v.borrow();
                    let b = panel.as_ref()?.bindings.get((id - FIRST) as usize)?;
                    if b.check && event == BN_CLICKED as usize {
                        Some((b.field, 1 - b.value as i32))
                    } else if b.is_combo() && (event == CBN_SELCHANGE as usize || event == SELENDOK) {
                        let n = send(b.hwnd, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
                        (n < b.items).then_some((b.field, n as i32))
                    } else {
                        None
                    }
                });
                if let Some((field, n)) = choice {
                    let offer=field==Field::LineMotion && n==4 && draft_values().0.line_motion!=4 && draft_values().0.auto_width;
                    if matches!(field,Field::UiTheme|Field::StripTheme|Field::Gradient) {
                        apply_live(&[(field,n)]);
                    } else {stage(field,n);}
                    if offer && popup::ask(hwnd,DISPLAY_RELEASE_NAME,loc::tr("При движении справа налево текст идёт ровнее при постоянной ширине. Отключить подстройку ширины под текст?"),false)==IDYES {
                        stage(Field::AutoWidth,0);
                    }
                    restart_preview(Some(field.kind()));
                    refresh();
                }
            } else if event == BN_CLICKED as usize {
                let (s, _) = draft_values();
                match id {
                    340 => stage(Field::Offset, (s.lyrics_offset - 200).max(-10000)),
                    341 => stage(Field::Offset, (s.lyrics_offset + 200).min(10000)),
                    342 => stage(Field::Offset, 0),
                    343 => stage(Field::SongOffset,(s.song_offset-50).max(-10000)),
                    344 => stage(Field::SongOffset,(s.song_offset+50).min(10000)),
                    345 => stage(Field::SongOffset,0),
                    210 => stage(Field::X, placement::clamp_x(s.layout.x.saturating_sub(10))),
                    211 => stage(Field::X, placement::clamp_x(s.layout.x.saturating_add(10))),
                    _ => return LRESULT(0),
                }
                refresh();
            }
            LRESULT(0)
        }
        WM_TIMER if live_resize::active(hwnd)=>LRESULT(0),
        WM_TIMER if wp.0==0x5757 => {let _=KillTimer(Some(hwnd),0x5757);refresh();LRESULT(0)}
        WM_TIMER if wp.0==transition::TIMER => {transition::tick(hwnd); LRESULT(0)}
        WM_TIMER => {
            if IsIconic(hwnd).as_bool() {return LRESULT(0);}
            if wp.0 == 1 {
                refresh();
                updates::poll(hwnd);
            } else if wp.0 == 2 {
                update_hover_preview();
                PANEL.with(|p| {
                    if let Ok(p) = p.try_borrow() {
                        if let Some(p) = p.as_ref() {
                            let _ = InvalidateRect(Some(p.preview), None, false);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            if is_open() {
                rebuild();
            }
            LRESULT(0)
        }
        WM_THEMECHANGED => {
            let theme = UI_THEME.with(|v| v.get());
            apply_window_theme(hwnd, theme);
            let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
            LRESULT(0)
        }
        WM_CLOSE => {
            if confirm_close(hwnd) {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            finder::clear();
            updates::closed();
            full_download::clear();model_storage::clear();
            let closed=Instant::now();
            crate::with_all(|a| a.last_popup_use=Some(closed));
            live_resize::end(hwnd);
            TICKS.with(|v|v.borrow_mut().clear());
            SWITCHES.with(|v|v.borrow_mut().clear());
            PREVIEW.with(|v| {
                v.borrow_mut().take();
            });
            DROPPED.with(|v| v.set(None));
            PANEL.with(|p| {
                p.borrow_mut().take();
            });
            crate::refresh_clock();
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn rounded_popup(hwnd:HWND,w:i32,h:i32,diameter:i32) {
    // Let the compositor antialias the corners and supply the popup shadow.
    let none=0xfffffffeu32;
    if set_dwm_attribute(hwnd,33,&2i32 as *const _ as *const c_void,4)>=0 {
        let _=set_dwm_attribute(hwnd,34,&none as *const _ as *const c_void,4);
    } else {
        let region=CreateRoundRectRgn(0,0,w+1,h+1,diameter,diameter);
        if SetWindowRgn(hwnd,Some(region),true)==0 {let _=DeleteObject(region.into());}
    }
}

unsafe fn send(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    SendMessageW(hwnd, msg, Some(wp), Some(lp))
}

pub fn filter_message(msg: &MSG) -> bool {
    let hwnd = PANEL.with(|p| p.borrow().as_ref().map(|p| p.hwnd));
    let Some(hwnd) = hwnd else { return false; };
    if unsafe{context_help::filter(hwnd,msg)||finder::key(hwnd,msg)}{return true;}
    let keyboard = match msg.message {
        WM_KEYDOWN if matches!(msg.wParam.0, 9 | 37..=40) => Some(true),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN => Some(false),
        _ => None,
    };
    unsafe {
        if let Some(keys) = keyboard {
            if KEYBOARD_FOCUS.with(|v| v.replace(keys)) != keys {
                let focus = GetFocus();
                if IsChild(hwnd, focus).as_bool() {
                    let _ = InvalidateRect(Some(focus), None, false);
                }
            }
        }
        IsDialogMessageW(hwnd, msg).as_bool()
    }
}

// Win32 theme helpers are optional: owner-drawn content remains readable on older Windows.
#[link(name = "uxtheme")]
extern "system" {
    #[link_name = "SetWindowTheme"]
    fn set_window_theme(hwnd: HWND, sub_app: *const u16, sub_id: *const u16) -> i32;
}
#[link(name = "dwmapi")]
extern "system" {
    #[link_name = "DwmSetWindowAttribute"]
    fn set_dwm_attribute(hwnd: HWND, attribute: u32, value: *const c_void, size: u32) -> i32;
}

thread_local! {
    static KEYBOARD_FOCUS:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static UI_THEME:std::cell::Cell<u32>=const {std::cell::Cell::new(2)};
    static UI_SCALE:std::cell::Cell<f32>=const {std::cell::Cell::new(1.0)};
    static PREVIEW:RefCell<Option<PreviewState>>=const {RefCell::new(None)};
    static DROPPED:std::cell::Cell<Option<HWND>>=const {std::cell::Cell::new(None)};
}
struct HoverPreview {
    key: (usize, usize),
    settings: Settings,
    kind: u32,
}
struct PreviewState {
    glow: Option<design::Glow>,
    renderers: [crate::SettingsPreview; 2],
    started: Instant,
    kind: u32,
    hover: Option<HoverPreview>,
}
#[repr(C)]
struct DrawItem {
    control_type: u32,
    control_id: u32,
    item_id: u32,
    action: u32,
    state: u32,
    hwnd: HWND,
    dc: HDC,
    rect: RECT,
    data: usize,
}
#[repr(C)]
struct MeasureItem {
    control_type: u32,
    control_id: u32,
    item_id: u32,
    item_width: u32,
    item_height: u32,
    data: usize,
}

fn color(c: Rgb) -> COLORREF {
    COLORREF(c.0 as u32 | ((c.1 as u32) << 8) | ((c.2 as u32) << 16))
}
fn ui_palette() -> appearance::Palette {
    appearance::palette(UI_THEME.with(|v| v.get()))
}
fn allow_window_dark(hwnd: HWND, dark: bool) {
    let Some(module)=crate::theme_module() else { return; };
    unsafe {
        if let Some(address) =
            GetProcAddress(module, PCSTR(133usize as *const u8))
        {
            let allow: unsafe extern "system" fn(HWND, bool) -> bool = std::mem::transmute(address);
            let _ = allow(hwnd, dark);
        }
    }
}

// Do not rebuild controls during hover: that would destroy the open list.
fn display_theme(theme:u32) {
    let changed=UI_THEME.with(|v|v.replace(theme))!=theme;
    if let Some(hwnd)=window() {
        if changed{apply_window_theme(hwnd,theme);transition::repaint(hwnd);}
        // A popup is a separate layered HWND. Its last accepted pixels may
        // differ from the parent even with an unchanged hover row/revision.
        // On the existing hover tick, retry a failed palette submission.
        if let Some(combo)=DROPPED.with(|v|v.get()) {unsafe {list_scroll::sync_theme(combo,changed);}}
    }
}

fn resize_edge(p:POINT,r:RECT)->Option<u32>{
    Some(match (p.x<7,p.x>=r.right-7,p.y<7,p.y>=r.bottom-7) {
        (true,_,true,_)=>HTTOPLEFT, (_,true,true,_)=>HTTOPRIGHT,
        (true,_,_,true)=>HTBOTTOMLEFT, (_,true,_,true)=>HTBOTTOMRIGHT,
        (true,_,_,_)=>HTLEFT, (_,true,_,_)=>HTRIGHT, (_,_,true,_)=>HTTOP, (_,_,_,true)=>HTBOTTOM,
        _=>return None
    })
}
fn apply_window_theme(hwnd: HWND, theme: u32) {
    let p = appearance::palette(theme);
    let dark = (!p.light) as i32;
    allow_window_dark(hwnd, !p.light);
    unsafe {
        let _=set_dwm_attribute(hwnd,33,&3i32 as *const _ as *const c_void,4);
        let _ = set_dwm_attribute(hwnd, 20, &dark as *const _ as *const c_void, 4);
        for (attribute, c) in [(35, p.bg), (36, p.text)] {
            let c = color(c).0;
            let _ = set_dwm_attribute(hwnd, attribute, &c as *const _ as *const c_void, 4);
        }
    }
    crate::set_menu_theme(!p.light);
}

fn restart_preview(kind: Option<u32>) {
    PREVIEW.with(|v| {
        let mut v = v.borrow_mut();
        if let Some(p) = v.as_mut() {
            p.started = Instant::now();
            p.hover = None;
            if let Some(kind) = kind {
                p.kind = kind;
            }
        } else {
            *v = Some(PreviewState {
                glow:None,
                renderers: std::array::from_fn(|_| crate::SettingsPreview::new()),
                started: Instant::now(),
                kind: kind.unwrap_or(0),
                hover: None,
            });
        }
    });
    PANEL.with(|v| {
        if let Ok(v) = v.try_borrow() {
            if let Some(p) = v.as_ref() {
                unsafe {
                    let _ = InvalidateRect(Some(p.preview), None, false);
                }
            }
        }
    });
}

fn choose_color(hwnd: HWND, id: i32) {
    let end=id==COLOR_END;
    let s = draft_values().0;
    if id==COLOR_GLOW && (!s.text_glow || s.text_glow_mode!=2){return;}
    if matches!(id,COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST) && s.text_gradient!=2{return;}
    let initial = if id==COLOR_GRADIENT_FIRST{s.gradient_first}else if id==COLOR_GRADIENT_LAST{s.gradient_last}else if id==COLOR_GLOW{s.text_glow_rgb}else if id==COLOR_WORD{s.word_rgb}else if id==COLOR_LINE{s.line_rgb}else if id==COLOR_TEXT {s.text_rgb} else if end { s.custom_color_end } else { s.custom_color };
    if let Some(rgb)=picker::open(hwnd,initial) {
        if matches!(id,COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST){
            stage(if id==COLOR_GRADIENT_FIRST{Field::GradientFirst}else{Field::GradientLast},rgb as i32);
        }else if id==COLOR_GLOW{
            stage(Field::TextGlowRgb,rgb as i32);
        }else if matches!(id,COLOR_WORD|COLOR_LINE){stage(if id==COLOR_LINE{Field::LineRgb}else{Field::WordRgb},rgb as i32);}else if id==COLOR_TEXT {
            stage(Field::TextRgb,rgb as i32);
            stage(Field::Color,3);
        } else {
            apply_live(&[(if end {Field::EndColor} else {Field::StartColor},rgb as i32),(Field::StripTheme,7)]);
        }
        restart_preview(if id==COLOR_GLOW || matches!(id,COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST){Some(6)}else{None});
        refresh();
    }
}

unsafe fn fill(dc: HDC, rect: RECT, c: Rgb) {
    SetDCBrushColor(dc, color(c));
    let _ = FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
}
unsafe fn rounded(dc: HDC, rect: RECT, bg: Rgb, border: Rgb, radius: i32) {
    let old_b = SelectObject(dc, GetStockObject(DC_BRUSH));
    let old_p = SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, color(bg));
    SetDCPenColor(dc, color(border));
    let _ = RoundRect(dc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);
    SelectObject(dc, old_b);
    SelectObject(dc, old_p);
}
unsafe fn label_dc(dc:HDC,text:&str,rect:RECT,c:Rgb,flags:DRAW_TEXT_FORMAT) {
    let flags=if loc::rtl() && !text.is_ascii() {
        if flags.contains(DT_CENTER){flags|DT_RTLREADING}else{flags|DT_RTLREADING|DT_RIGHT}
    }else{flags};
    design::text(dc,loc::tr(text),rect,c,flags);
}
fn window_text(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let len = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..len])
    }
}

thread_local!{
    static SWITCHES:RefCell<std::collections::HashMap<isize,(bool,f32,Instant)>>=RefCell::new(Default::default());
}
// Match the card's frame clock instead of relying on low-priority WM_TIMER
// during continuous pointer input. Keep the native timers for modal loops.
thread_local! {
    static TICKS:RefCell<Vec<(HWND,usize)>>=const{RefCell::new(Vec::new())};
    static OPEN_INDEX:std::cell::Cell<isize>=const{std::cell::Cell::new(-1)};
    static CANCELED_OPTION:std::cell::Cell<Option<(HWND,isize)>>=const{std::cell::Cell::new(None)};
}
// Native keyboard browsing updates CB_GETCURSEL before it is accepted. Restore
// the pre-open index silently on cancellation; CB_SETCURSEL does not notify
// the settings draft as a user selection. Enter / row-click remain native.
unsafe fn restore_combo_choice(control:HWND,index:isize){
    if index>=-1 && index<send(control,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0
        && send(control,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0!=index {
        send(control,CB_SETCURSEL,WPARAM(index as usize),LPARAM(0));
        let _=InvalidateRect(Some(control),None,false);
    }
}
fn animate(hwnd:HWND,timer:usize){
    TICKS.with(|v|{
        let mut ticks=v.borrow_mut();
        if !ticks.contains(&(hwnd,timer)){ticks.push((hwnd,timer));}
    });
    crate::refresh_clock();
}
fn stop_motion(hwnd:HWND,timer:usize){
    TICKS.with(|v|v.borrow_mut().retain(|x|*x!=(hwnd,timer)));
}
pub(super) fn animating()->bool{TICKS.with(|v|!v.borrow().is_empty())}
pub(super) unsafe fn motion_frame(){
    thread_local! { static DUE:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)}; }
    if !animating(){DUE.set(None);return}
    // Separate control cadence from the shared clock, e.g. a 360 Hz strip.
    let now=Instant::now();
    if let Some(due)=DUE.get() {if now+Duration::from_micros(450)<due{return;}}
    let period=Duration::from_secs_f64(1.0/120.0);
    DUE.set(Some(DUE.get().filter(|d|*d+period>=now).unwrap_or(now)+period));
    let ticks=TICKS.with(|v|v.borrow().clone());
    for (hwnd,timer) in ticks {
        if !IsWindow(Some(hwnd)).as_bool(){stop_motion(hwnd,timer);continue;}
        if timer == segments::TIMER { segments::frame(hwnd); continue; }
        if timer == sidebar::TIMER {sidebar::frame(hwnd);}
        else
        if timer==SWITCH_TIMER {switch_frame(hwnd,0,timer,0);}
        else {send(hwnd,WM_TIMER,WPARAM(timer),LPARAM(0));}
        let _=RedrawWindow(Some(hwnd),None,None,RDW_UPDATENOW|RDW_NOCHILDREN);
    }
}
const SWITCH_TIMER:usize=0x5755;
unsafe extern "system" fn switch_frame(hwnd:HWND,_:u32,id:usize,_:u32){
    let done=SWITCHES.with(|s|[true,false].iter().all(|&switch|s.borrow().get(&motion_id(hwnd,switch)).is_none_or(|v|v.2.elapsed().as_millis()>=420)));
    if done {stop_motion(hwnd,id);let _=KillTimer(Some(hwnd),id);}
    // While the knob moves the label is static, even on a wide 2K window.
    let mut r=RECT::default();
    let toggle=PANEL.with(|p|p.try_borrow().ok().is_some_and(|p|p.as_ref()
        .is_some_and(|p|p.bindings.iter().any(|b|b.hwnd==hwnd && b.check))));
    if toggle && GetClientRect(hwnd,&mut r).is_ok() {
        r.left=(r.right-UI_SCALE.with(|v|(52.*v.get()).ceil() as i32)).max(0);
        let _=InvalidateRect(Some(hwnd),Some(&r),false);
    } else {
        let _=InvalidateRect(Some(hwnd),None,false);
    }
}
fn motion_id(hwnd:HWND,switch:bool)->isize{
    if switch {!(hwnd.0 as isize)}else{hwnd.0 as isize}
}
fn switch_position(on:bool,from:f32,elapsed:f32)->f32 {
    let target=u8::from(on) as f32;
    let previous=1.-target;
    // Finish an interrupted stroke in at most 28 ms. No pending click queue.
    let finish=0.028*(from-previous).abs().min(1.);
    if elapsed<finish {return from+(previous-from)*(elapsed/finish);}
    // Preserve the initial acceleration, but stop at the physical end of the track.
    let travel = crate::card::bezier((elapsed-finish)/0.36,[0.27,0.75,0.19,1.26]);
    previous + (target - previous) * travel.clamp(0., 1.)
}
unsafe fn progress(hwnd:HWND,on:bool,switch:bool)->f32{
    control_motion(hwnd, on, switch, crate::card::button_curve)
}

// Only the thumb stretches on press. Release it once, without the rebound
// used by ordinary buttons, so it cannot shrink the track after landing.
fn thumb_pressure(elapsed: f32, from: Option<f32>) -> f32 {
    let t = crate::card::bezier(elapsed / 0.17, [0.25, 0.1, 0.25, 1.]);
    from.map_or(t, |start| start * (1. - t))
}

unsafe fn control_motion(hwnd: HWND, on: bool, switch: bool, pressure: fn(f32, Option<f32>) -> f32) -> f32 {
    SWITCHES.with(|s|{
        let mut map=s.borrow_mut();
        let now=Instant::now();
        let state=map.entry(motion_id(hwnd,switch)).or_insert((switch&&on,u8::from(switch&&on) as f32,now-Duration::from_secs(1)));
        let elapsed=now.duration_since(state.2).as_secs_f32();
        let current=if switch {
            switch_position(state.0,state.1,elapsed)
        } else {
            pressure(elapsed,(!state.0).then_some(state.1))
        };
        if state.0!=on {
            *state=(on,current,now);
            animate(hwnd,SWITCH_TIMER);
            SetTimer(Some(hwnd),SWITCH_TIMER,32,Some(switch_frame));
        }
        current
    })
}
unsafe fn draw_control(lp: LPARAM) {
    if lp.0 == 0 {
        return;
    }
    let item = &*(lp.0 as *const DrawItem);
    if item.control_type==2 && item.control_id==DIFF as u32 {changes::row(item);return;}
    if item.control_type==3 {
        // An owner-drawn CBS_DROPDOWNLIST uses WM_DRAWITEM for two different
        // surfaces. The collapsed selection is NOT a popup row. Painting a row
        // into rcItem leaks a square swatch (and the row's label inset) over
        // the rounded field, outside our buffered WM_PAINT.
        const ODS_COMBOBOXEDIT:u32=0x1000;
        if item.state & ODS_COMBOBOXEDIT!=0 || (!item.hwnd.0.is_null() && WindowFromDC(item.dc)==item.hwnd) {
            let _=InvalidateRect(Some(item.hwnd),None,false);
            return;
        }
        if list_scroll::defer_row(item) {return;}
    }
    if item.control_type==4 && PANEL.with(|v|v.try_borrow().is_err()) {
        let _=InvalidateRect(Some(item.hwnd),None,false);
        return;
    }
    paint_button_frame(item, |frame| paint_control(frame,item.dc));
}

unsafe fn paint_button_frame(item:&DrawItem, paint:impl FnOnce(&DrawItem)) {
    let r=item.rect;
    if item.control_type!=4 || r.left!=0 || r.top!=0 || r.right<=0 || r.bottom<=0 {
        return paint(item);
    }
    let Some(frame)=Surface::new(r.right,r.bottom) else {return paint(item)};
    SetBkMode(frame.dc,TRANSPARENT);
    paint(&DrawItem{dc:frame.dc,..*item});
    #[cfg(not(test))]
    let _=BitBlt(item.dc,0,0,r.right,r.bottom,Some(frame.dc),0,0,SRCCOPY);
    #[cfg(test)] {
        let painted=BitBlt(item.dc,0,0,r.right,r.bottom,Some(frame.dc),0,0,SRCCOPY);
        sidebar_card_probe::accepted(item,&frame,painted.is_ok());
    }
}

unsafe fn paint_control(item:&DrawItem,target:HDC) {
    let p = ui_palette();
    let (scale, font, medium, navigation, page, checked, choice, differences) = PANEL
        .with(|v| {
            let v = v.try_borrow().ok()?;
            let p = v.as_ref()?;
            let checked = p.bindings.iter().find(|b| b.hwnd == item.hwnd && b.check).map(|b| b.value != 0);
            let choice = p.bindings.iter().find_map(|b| b.choices.iter().enumerate().find(|(_, (hwnd, _))| *hwnd == item.hwnd)
                .map(|(i, &(_, value))| (b.field, value, value==b.value, segments::Slice::at(b, i))));
            Some((p.scale, p.fonts.font,p.fonts.medium, p.fonts.navigation, p.page, checked, choice, p.diff_open))
        })
        .unwrap_or((1.0, HFONT(GetStockObject(DEFAULT_GUI_FONT).0), HFONT(GetStockObject(DEFAULT_GUI_FONT).0),HFONT(GetStockObject(DEFAULT_GUI_FONT).0),0,None,None,false));
    let old_font = SelectObject(item.dc, HGDIOBJ(font.0));
    let mut rc = item.rect;
    let pad = (10.0 * scale).round() as i32;
    if item.control_type == 3 {
        let hover = item.state & 1 != 0;
        let selected=DROPPED.with(|v|v.get()==Some(item.hwnd)) && OPEN_INDEX.with(|v|v.get()==item.item_id as isize);
        let surface=list_scroll::surface_color(p);
        fill(item.dc,rc,surface);
        rc.right-=list_scroll::visible_gutter(item.hwnd);
        let index = if item.item_id == u32::MAX {
            send(item.hwnd, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0
        } else {
            item.item_id as isize
        };
        let profile_row=GetDlgCtrlID(item.hwnd)==profiles::SELECT && index>=0 && item.item_id!=u32::MAX && item.state&0x1000==0;
        if profile_row{
            let pad=list_scroll::content_pad();
            rc.left+=pad;rc.right-=pad+(2.*scale).round() as i32;
            if !list_scroll::native_profile_boundary_touches(item.hwnd,index as i32,hover){
                design::profile_separator(item.hwnd,item.dc,index as usize,rc,p);
            }
        }
        if selected || hover {
            let inset=(4.*scale).round() as i32;
            let bg=if selected{mix(surface,p.accent,0.115)}else{mix(surface,p.text,if profile_row{0.055}else{0.05})};
            let pill=if profile_row{design::profile_pill(rc)}else{
                RECT{left:rc.left+inset,top:rc.top+1,right:rc.right-inset,bottom:rc.bottom-1}
            };
            design::box_bg(item.dc,pill,bg,bg,if profile_row{(8.*scale).round() as i32}else{2*inset});
        }
        if index >= 0 {
            let len = send(item.hwnd, CB_GETLBTEXTLEN, WPARAM(index as usize), LPARAM(0)).0;
            if (0..4096).contains(&len) {
                let mut buf = vec![0u16; len as usize + 1];
                send(item.hwnd, CB_GETLBTEXT, WPARAM(index as usize), LPARAM(buf.as_mut_ptr() as isize));
                // Four-DIP list inset + nine-DIP option padding.
                let option_pad=((if profile_row{9.}else{13.})*scale).round() as i32;
                rc.left += option_pad;
                rc.right -= option_pad;
                if selected {
                    let side=(15.*scale).round() as i32;
                    design::icon(item.dc,Icon::Check,rc.right-side,(rc.top+rc.bottom-side)/2,side,p.accent);
                    rc.right-=side+pad/2;
                }
                let label=String::from_utf16_lossy(&buf[..len as usize]);
                let ink=if selected{p.accent}else{p.text};
                // ODS_COMBOBOXEDIT belongs to the closed field, not a popup row.
                if item.state&0x1000==0 && item.item_id!=u32::MAX {
                    design::combo_row_label(item.hwnd,item.dc,index as usize,&label,rc,ink,p);
                }else{design::combo_label(item.hwnd,item.dc,index as usize,&label,rc,ink,p);}
            }
        }
    } else {
        let id = item.control_id as i32;
        let group = (GROUP_START..GROUP_START + GROUPS.len() as i32).contains(&id);
        let subtab = (101..100 + PAGES as i32).contains(&id) && id!=100+CARD as i32;
        let chrome = matches!(id,MINIMIZE|MAXIMIZE|CLOSE);
        let footer = matches!(id,APPLY_ALL|CANCEL_ALL|DIFF_VIEW);
        let bg=if group||footer||chrome||matches!(id,LOGO|FEEDBACK|SEARCH|NAV_BACK|updates::NOTICE) {p.surface}else{p.bg};
        fill(item.dc,rc,bg);
        if id==LOGO {
            let _=DrawIconEx(item.dc,1,1,app_icon(128),rc.right-2,rc.bottom-2,0,None,DI_NORMAL);
            return;
        }
        if context_help::warning(id){
            // A small amber icon on the canvas, no frame or white outline.
            if context_help::action_warning(id){fill(item.dc,rc,p.surface);}
            let px=|v:f32|(v*scale).round() as i32;
            let (cx,cy)=((rc.left+rc.right)/2,(rc.top+rc.bottom)/2);
            let side=px(20.);
            let ink=context_help::warning_ink(p.light);
            design::icon(item.dc,Icon::Warning,cx-side/2,cy-side/2,side,ink);
            if item.state&0x10!=0 && KEYBOARD_FOCUS.with(|v|v.get()){
                let y=rc.bottom-px(2.);
                fill(item.dc,RECT{left:cx-px(6.),right:cx+px(6.),top:y,bottom:y+px(1.).max(1)},ink);
            }
            SelectObject(item.dc,old_font);
            return;
        }
        let active = if group { (id-GROUP_START) as usize==sidebar::selected(page) }
            else if subtab { id-100==page as i32 }
            else if id==DIFF_VIEW {differences} else {choice.is_some_and(|c|c.2)};
        let down=item.state & 1!=0;
        let press = if chrome || choice.is_some_and(|c| c.3.is_some()) { 0. } else if checked.is_some() {
            control_motion(item.hwnd, down, false, thumb_pressure)
        } else { progress(item.hwnd, down, false) };
        let nav=if group {Some(sidebar::tint(item.hwnd,active,down))}else{None};
        let disabled=item.state & 4!=0;
        let pos=|n:i32| (n as f32 * scale).round() as i32;
        let accent_bg=mix(p.surface,p.accent,if p.light {0.12}else{0.19});
        let primary=id==APPLY_ALL && !disabled;
        let fg=if disabled {mix(p.muted,p.surface,0.28)}
            else if primary { if p.light {(255,255,255)}else{(13,16,24)} }
            else if let Some((on,_))=nav {mix(p.muted,p.accent,on)}
            else if active || (LINK_COVER..=LINK_KARAOKE).contains(&id) || id==profiles::SAVE || id==FEEDBACK {p.accent}
            else if subtab || group || id==DIFF_VIEW || chrome {p.muted} else {p.text};
        let text=if context_help::is(id){"?".to_owned()}else{window_text(item.hwnd)};
        let cy=(rc.top+rc.bottom)/2;
        let cx=(rc.left+rc.right)/2;
        let inset=|n:i32| RECT{left:rc.left+pos(n),top:rc.top+pos(n),right:rc.right-pos(n),bottom:rc.bottom-pos(n)};
        let center=DT_CENTER|DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS;
        if id==updates::NOTICE {
            updates::paint(item.dc, rc, scale, p, down, press);
        } else if chrome {
            if down {design::box_bg(item.dc,inset(4),accent_bg,accent_bg,pos(8));}
            let glyph=match id {
                MINIMIZE => Icon::Minimize,
                MAXIMIZE if GetParent(item.hwnd).is_ok_and(|w| IsZoomed(w).as_bool())=>Icon::Restore,
                MAXIMIZE=>Icon::Maximize,
                _=>Icon::Close,
            };
            design::icon(item.dc,glyph,cx-pos(8),cy-pos(8),pos(16),fg);
        } else if id==connections::HELP {
            // Inline disclosure: a native keyboard button with the accent link
            // treatment from the approved overview, not a second primary action.
            let opened=PANEL.with(|v|v.try_borrow().ok().is_some_and(|p|p.as_ref().is_some_and(|p|p.connection_help)));
            let size=pos(16);
            design::icon(item.dc,Icon::Chevron(if opened{0.}else{-0.5}),rc.left,cy-size/2,size,p.accent);
            label_dc(item.dc,&text,RECT{left:rc.left+pos(20),..rc},p.accent,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
        } else if let Some(on)=checked {
            let ww=pos(42);
            let hh=pos(23);
            let tx=rc.right-ww;
            let ty=cy-hh/2;
            let track=RECT{left:tx,top:ty,right:rc.right,bottom:ty+hh};
            let k=progress(item.hwnd,on,true);
            let knob=pos(15);
            let thumb_width = knob + (pos(6) as f32 * press).round() as i32;
            let xx = tx + pos(4) + ((ww - thumb_width - 2*pos(4)) as f32 * k).round() as i32;
            let yy=cy-knob/2;
            let off=if p.light {(182,186,202)}else{mix(p.border,p.muted,0.40)};
            let color=if disabled {mix(p.bg,p.muted,0.28)}else{mix(off,p.accent,k.clamp(0.,1.))};
            design::box_bg(item.dc,track,color,color,hh/2);
            let knob_color=if p.light{(255,255,255)}else{mix((255,255,255),(16,26,32),k.clamp(0.,1.))};
            design::box_bg(item.dc,RECT{left:xx,top:yy,right:xx+thumb_width,bottom:yy+knob},knob_color,knob_color,knob/2);
            let field=RECT{right:rc.right-pos(if disabled{88}else{57}),..rc};
            if RectVisible(target,&field).as_bool() {
                label_dc(item.dc,&text,field,if disabled {p.muted}else{p.text},DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
            }
        } else if subtab {
            SelectObject(item.dc,HGDIOBJ(medium.0));
            label_dc(item.dc,&text,rc,fg,center);
            if active {
                let width=mask_text_width(medium,&text).min(rc.right-rc.left-pos(8));
                let x=(rc.left+rc.right-width)/2;
                fill(item.dc,RECT{left:x,top:rc.bottom-pos(2),right:x+width,bottom:rc.bottom},p.accent);
            }
        } else if let Some((Field::Text,value,_,_))=choice {
            let background=if down {accent_bg}else if active {mix(p.surface,p.accent,0.07)}else{p.surface};
            design::box_bg(item.dc,rc,background,if active {p.accent}else{p.border},pos(11));
            let glyph=[Icon::Picture,Icon::Note,Icon::Title,Icon::Artist,Icon::Lyrics][value.min(4)];
            // The content tiles have their own icon slot. Centre the finished pixel
            // box once, including at fractional DPI, without moving the label.
            let side=pos(25);
            let x=(rc.left+rc.right-side+1)/2;
            // Align the bottom of the visible ink, not the 24-unit view box:
            // Picture reaches y=22, Note y=20.1, Lyrics y=20.5, the rest y=21.
            let ink_bottom=[22.,20.1,21.,21.,20.5][value.min(4)];
            let y=rc.top+(38.*scale-(ink_bottom+0.95)*side as f32/24.).round() as i32;
            design::icon(item.dc,glyph,x,y,side,fg);
            let label=RECT{top:rc.top+pos(45),bottom:rc.bottom-pos(11),left:rc.left+pos(4),right:rc.right-pos(4)};
            design::styled(item.dc,&text,label,fg,center,pos(14),400);
        } else {
            let segment = choice.and_then(|c| c.3);
            if let Some(slice) = segment {
                let outline=RECT{left:if slice.index==0{rc.left}else{rc.left-pos(16)},right:if slice.last(){rc.right}else{rc.right+pos(16)},..rc};
                design::box_bg(item.dc,outline,p.surface,p.border,pos(10));
                slice.paint(item.hwnd, item.dc, rc, scale, p.accent);
            } else if id==SEARCH {
                let base=mix(p.surface,p.text,0.065);
                let tint=mix(base,p.accent,if down {0.23} else {press.max(0.)*1.6});
                design::box_bg(item.dc,inset((2.-press*18.).round().max(0.) as i32),tint,tint,pos(10));
            } else if id!=DIFF_VIEW || down || active {
                let background=if primary {p.accent}
                    else if down {mix(p.surface,p.accent,0.23)}
                    else if active||id==profiles::SAVE {accent_bg}else{p.surface};
                // Keep the original geometric press/release curve, but colour
                // belongs to the stable selected/held state, not its overshoot.
                let background=if let Some((on,hold))=nav {
                    let base=mix(p.surface,accent_bg,on);
                    let pressed=mix(mix(p.surface,p.accent,0.23),p.accent,0.09*1.6);
                    mix(base,pressed,hold)
                }else{background};
                let border=if primary||group {background}
                    else if id==profiles::SAVE {mix(p.surface,p.accent,0.23)}else{p.border};
                design::box_bg(item.dc,inset((2.-press*18.).round().max(0.) as i32),if group{background}else{mix(background,p.accent,press.max(0.)*1.6)},border,pos(10));
            }
            if matches!(id,COLOR_TEXT|COLOR_START|COLOR_END|COLOR_GLOW|COLOR_GRADIENT_FIRST|COLOR_GRADIENT_LAST) {
                if let Some(hex)=text.split('#').next_back().and_then(|v|u32::from_str_radix(v,16).ok()) {
                    let swatch=RECT{left:rc.left+pos(9),top:cy-pos(9),right:rc.left+pos(27),bottom:cy+pos(9)};
                    design::box_bg(item.dc,swatch,picker::unpack(hex),p.border,pos(5));
                    let name=if matches!(id,COLOR_TEXT|COLOR_GLOW){text.clone()}else{format!("#{hex:06X}")};
                    label_dc(item.dc,&name,RECT{left:swatch.right+pos(5),right:rc.right-pos(6),..rc},fg,center);
                }
                SelectObject(item.dc,old_font);
                return
            }
            let glyph=match id {
                profiles::SAVE=>Some(Icon::Save),
                _ if group=>Some([Icon::Widget,Icon::Brush,Icon::Mic,Icon::Translate,Icon::Sliders,Icon::Games,Icon::Gear,Icon::Lyrics,Icon::Card][(id-GROUP_START) as usize]),
                _=>None,
            };
            let selected_font=if group || id==SEARCH {navigation} else if id==DIFF_VIEW {font}else{medium};
            SelectObject(item.dc,HGDIOBJ(selected_font.0));
            let ink=segment.filter(|_| !disabled).map_or(fg, |slice| slice.ink(p.muted,p.accent));
            if let Some(glyph)=glyph {
                let size=pos(if group{21}else{19});
                let zoom=(press*pos(9) as f32).round() as i32;
                let gap=pos(9);
                let label_w=mask_text_width(selected_font,&text).min(rc.right-rc.left-size-gap-pos(10));
                let x=if group{rc.left+pos(10)}else{cx-(label_w+size+if label_w>0{gap}else{0})/2};
                design::icon(item.dc,glyph,x-zoom,cy-size/2-zoom,size+2*zoom,ink);
                if label_w>0 {
                    let r=RECT{left:x+size+gap,right:(x+size+gap+label_w+pos(3)).min(rc.right-pos(4)),..rc};
                    label_dc(item.dc,&text,r,ink,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
                }
            } else if matches!(choice,Some((Field::Shape,_,_,_))) {
                design::styled(item.dc,&text,inset(4),ink,center,pos(14),500);
            } else {
                let mut field=inset(3);
                if disabled&&matches!(id,COLOR_LINE|COLOR_WORD){field.left+=pos(35);}
                label_dc(item.dc,&text,field,ink,center);
            }
            SelectObject(item.dc,HGDIOBJ(font.0));

        }
        if item.state & 0x10 != 0 && KEYBOARD_FOCUS.with(|v| v.get()) {
            let y = rc.bottom - pos(4);
            let ink = if primary { fg } else { p.accent };
            fill(item.dc, RECT { left: cx-pos(9), right: cx+pos(9), top:y, bottom:y+pos(2).max(1) }, ink);
        }
    }
    SelectObject(item.dc, old_font);
}

unsafe fn paint_panel(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let target=BeginPaint(hwnd,&mut ps);
    if PANEL.with(|state|state.try_borrow().is_err()) {
        let _=EndPaint(hwnd,&ps);
        let _=PostMessageW(Some(hwnd),WM_LAYOUT,WPARAM(1),LPARAM(0));
        return;
    }
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let p = ui_palette();
    if !RectVisible(target, &client).as_bool() {
        let _ = EndPaint(hwnd, &ps);
        return;
    }
    // Buffer the parent only. Keep the system clip region on the final
    // blit so sibling windows cannot leave empty rectangles on a restore.
    let buffer=Surface::new(client.right,client.bottom);
    let dc=buffer.as_ref().map_or(target,|b|b.dc);
    fill(dc, client, p.bg);
    PANEL.with(|state| {
        let Ok(state) = state.try_borrow() else { return };
        let Some(panel) = state.as_ref() else { return };
        let px = |v| panel.px(v);
        let rect=|x,y,w,h| {
            let x=if y<76{x}else{x+SIDE};
            let dy=if y>=FOOTER_Y {panel.extra_y}else{0};
            RECT{left:panel.inset+px(x),top:px(y)+dy,right:panel.inset+px(x+w),bottom:px(y+h)+dy}
        };
        let bottom=px(FOOTER_Y)+panel.extra_y;
        fill(dc,RECT{bottom:px(76),..client},p.surface);
        fill(dc,RECT{top:bottom,..client},p.surface);
        fill(dc,RECT{top:px(75),bottom:px(76),..client},p.border);
        fill(dc,RECT{top:bottom,bottom:bottom+px(1),..client},p.border);
        if !panel.expanded_card && !panel.diff_open {
            for &(id,x,y) in match panel.page {
                TIMING => &[(SONG_EDIT,LEFT,77),(7101,RIGHT,36)][..],
                MONITORS => &[(7100,LEFT,176)][..],
                _ => &[][..],
            } {
                let (enabled, focused) = GetDlgItem(Some(panel.hwnd), id).map(|edit| (
                    GetWindowLongW(edit, GWL_STYLE) as u32 & WS_DISABLED.0 == 0, edit == GetFocus(),
                )).unwrap_or((false, false));
                design::box_bg(dc,rect(x+270,BODY_Y+y,320,34),p.surface,p.numeric_edit_outline(enabled,focused),px(9));
            }
        }
        if panel.page==0 && !panel.expanded_card && !panel.diff_open {
            for (origin,row) in [(LEFT,200),(RIGHT,200)] {
                fill(dc,rect(origin,BODY_Y+row,COLUMN,1),p.border);
            }
        }
        if panel.page==SOURCE_PAGE&&!panel.diff_open{connections::decorate(panel,dc,p);}
        changes::paint_marks(panel,dc);
        let edge=panel.inset+px(SIDE);
        fill(dc,RECT{right:edge,..client},p.surface);
        fill(dc,RECT{left:edge-1,right:edge,..client},p.border);
        for (title,y) in [("ПАНЕЛЬ",123),("СЛОВА",300),("НАСТРОЙКИ",478)]{
            design::styled(dc,loc::tr(title),rect(22-SIDE,y,190,30),p.muted,DT_VCENTER|DT_SINGLELINE,px(13),600);
        }
        let heading=if panel.diff_open{"Изменения"}else{GROUPS[page_group(panel.page)].0};
        design::styled(dc,loc::tr(heading),rect(SIDE+LEFT,12,680,52),p.text,DT_SINGLELINE|DT_VCENTER,px(26),700);
        let brand=make_font(px(19),700,text_fonts::fixed_face(24));
        let old=SelectObject(dc,HGDIOBJ(brand.0));
        label_dc(dc,"WaveBar",rect(71,12,204,52),p.text,DT_VCENTER|DT_SINGLELINE);
        SelectObject(dc,HGDIOBJ(panel.fonts.title_font.0));
        del_font(brand);
        let single=DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS;
        let title_width=if finder::is_open(){318-LEFT-12}else{550};
        label_dc(dc,"Предпросмотр",rect(LEFT,99,title_width,49),p.text,single);
        SelectObject(dc,HGDIOBJ(panel.fonts.font.0));
        // Keep the version centred on the Feedback button in the left rail.
        design::styled(dc,DISPLAY_RELEASE_NAME,rect(12-SIDE,FOOTER_Y+16,200,50),p.muted,single|DT_CENTER,px(13),400);
        let art_area=rect(LEFT,FOOTER_Y+18,46,46);
        let art = APPS.with(|apps| apps.try_borrow().ok()?.first().and_then(|a| a.snap.art.clone()));
        if let Some(art) = art {
            let side = art_area.right-art_area.left;
            let mut frame = Buf::new(side,side,0);
            frame.art(&art,0,0,side,px(6) as f32);
            blit_frame(dc,art_area,&frame,p.surface,None);
        } else {
            let _ = DrawIconEx(dc,art_area.left,art_area.top,app_icon(px(46)),px(46),px(46),0,None,DI_NORMAL);
        }
        SelectObject(dc,old);
    });
    if buffer.is_some() {
        let _=BitBlt(target,0,0,client.right,client.bottom,Some(dc),0,0,SRCCOPY);
    }
    let _ = EndPaint(hwnd,&ps);
}

unsafe extern "system" fn preview_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| preview_proc_inner(hwnd, msg, wp, lp))
}

// ShowWindow/DeferWindowPos can synchronously ask us to paint while the parent
// is still mutating the control tree. Schedule a complete frame after layout.
fn preview_ready() -> bool {
    PANEL.with(|p| p.try_borrow().is_ok()) && APPS.with(|v| v.try_borrow().is_ok())
        && PREVIEW.with(|v| v.try_borrow_mut().is_ok())
}

unsafe fn preview_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let target = BeginPaint(hwnd, &mut ps);
            if !preview_ready() || target.is_invalid() {
                let _ = EndPaint(hwnd, &ps);
                if let Ok(parent)=GetParent(hwnd) {
                    let _=PostMessageW(Some(parent),WM_LAYOUT,WPARAM(1),LPARAM(0));
                }
                return LRESULT(0);
            }
            #[cfg(test)]
            let preview_start = Instant::now();
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let dc = CreateCompatibleDC(Some(target));
            let bmp = CreateCompatibleBitmap(target, w, h);
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            let applied = values().0;
            let draft = draft_values().0;
            let (scale, font, medium, page, expanded, dirty) = PANEL
                .with(|v| v.try_borrow().ok().and_then(|v| v.as_ref().map(|v| (v.scale, v.fonts.font, v.fonts.medium, v.page, v.expanded_card, !v.draft.is_empty()))))
                .unwrap_or((1.0, HFONT(GetStockObject(DEFAULT_GUI_FONT).0),HFONT(GetStockObject(DEFAULT_GUI_FONT).0),0,false,false));
            let px = |v: i32| (v as f32 * scale).round() as i32;
            let _ = SelectObject(dc, HGDIOBJ(font.0));
            fill(dc, rc, ui_palette().bg);
            PREVIEW.with(|v| {
                let Ok(mut v) = v.try_borrow_mut() else { return };
                let v = v.get_or_insert_with(|| PreviewState {
                    glow:None,
                    renderers: std::array::from_fn(|_| crate::SettingsPreview::new()),
                    started: Instant::now(),
                    kind: 0,
                    hover: None,
                });
                let now = Instant::now();
                let elapsed=now.saturating_duration_since(v.started).as_secs_f32();
                let kind = if expanded { 7 } else { v.hover.as_ref().map_or(v.kind, |h| h.kind) };
                let after = v.hover.as_ref().map_or(draft, |h| h.settings);
                // Take both metadata and playback time from the same selected
                // session, once, before either renderer can consume wall time.
                let ix=chosen_index();
                let playback=APPS.with(|apps|{
                    let apps=apps.borrow();
                    let live=apps.get(ix).filter(|a|a.snap.has_session&&!a.snap.title.is_empty());
                    for renderer in &mut v.renderers { renderer.track(live.map(|a|&a.snap)); }
                    live.map(|a|(a.pos_ms(),a.snap.dur_ms,a.snap.playing))
                });
                let moment=crate::PreviewMoment::new(now,elapsed,playback,applied.duration.max(after.duration));
                let half = (w - px(28)) / 2;
                let half = half.max(1);
                for (i, s) in [applied, after].into_iter().enumerate() {
                    let p = appearance::palette(s.ui_theme);
                    let left = if i == 0 { 0 } else { w - half };
                    let panel_rect = RECT { left, top:0, right:left+half, bottom:h };
                    let well = RECT { left:left+px(14),top:px(28),right:left+half-px(14),bottom:h-px(12) };
                    let demo = if kind == 7 { 7 } else if page == WORDS || page==TIMING || (page==KARAOKE && matches!(kind,0|6)) || (page==TRANSITIONS && kind==6) {
                        6
                    } else if matches!(kind,0|6) && page!=3 {
                        if s.text_mode==3 && s.show_text { 6 } else { 0 }
                    } else { kind };
                    let renderer = &mut v.renderers[i];
                    renderer.app.scale = 2.0;
                    renderer.app.strip_h = 96;
                    let back = if kind != 7 && (if s.plate { appearance::strip_light(&s) } else { taskbar_is_light() }) {
                        (234,237,245)
                    } else { (37,36,53) };
                    let light = lum(back)>150.0;
                    let ink = if light {(34,36,55)}else{(248,246,255)};
                    let muted = if light {(100,103,127)}else{(196,191,215)};
                    let glow=if i==1 && !light && !expanded && (dirty||v.hover.is_some()) && i64::from(half)*i64::from(h)<=1_200_000 {
                        if v.glow.as_ref().is_none_or(|g|g.area!=panel_rect) {
                            v.glow=Some(design::Glow::new(panel_rect,back,px(14)));
                        }
                        if let Some(g)=v.glow.as_ref(){g.paint(dc);}
                        v.glow.as_ref()
                    } else {
                        rounded(dc,panel_rect,back,mix(back,muted,0.12),px(26));
                        None
                    };
                    let title = if i==0 { "До" } else { "После" };
                    SelectObject(dc,HGDIOBJ(medium.0));
                    label_dc(dc,title,RECT {left:left+px(20),right:left+half-px(20),top:px(8),bottom:px(33)},
                        ink,DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
                    SelectObject(dc,HGDIOBJ(font.0));
                    if (!s.layout.enabled && page == MONITORS) || (!s.hover_card && kind == 7) {
                        label_dc(dc,if kind==7 {"Наведение выключено"}else{"Виджет скрыт"},
                            well,muted,DT_SINGLELINE|DT_CENTER|DT_VCENTER);
                        continue;
                    }
                    // Equal card/font wells share pixels below their separate headings.
                    // Different inputs, a glow or a failed copy still use the normal draw.
                    let sample = page == 2 && kind != 5 && kind != 7;
                    if i == 1 && (sample || demo == 7) && applied == after && glow.is_none()
                        && well.right > well.left && well.bottom > well.top
                        && BitBlt(dc, well.left, well.top, well.right-well.left, well.bottom-well.top,
                            Some(dc), well.left-left, well.top, SRCCOPY).is_ok() {
                        #[cfg(test)]
                        if sample { transition::FADE_TIMING.with(|m| m.borrow_mut().font_copies += 1); }
                        continue;
                    }
                    if sample {
                        #[cfg(test)]
                        transition::FADE_TIMING.with(|m| m.borrow_mut().font_draws += 1);
                        draw_font_sample(dc,well,s,scale,ink,if light{p.accent}else{(193,180,255)});
                        continue;
                    }
                    let frame = renderer.render_at(s,demo,moment);
                    let mut area=well;
                    if page == MONITORS && kind != 7 {
                        area.bottom -= px(17);
                        // Project the same placement rules onto a miniature of the selected taskbar.
                        let (width, tray, dpi) = APPS.with(|v| {
                            v.borrow()
                                .get(chosen_index())
                                .and_then(|a| a.taskbar.as_ref())
                                .map(|b| ((b.client.right - b.client.left).max(1), b.tray_left, b.dpi))
                                .unwrap_or((1920, Some(1690), 96))
                        });
                        let thumb = placement::logical_px(frame.w, dpi).min(width);
                        let (x, _) = placement::position_in_client(
                            width,
                            1,
                            thumb,
                            1,
                            tray,
                            dpi,
                            renderer.app.placement(),
                        );
                        let bar = RECT {
                            left: well.left + px(11),
                            right: well.right - px(11),
                            top: well.bottom - px(16),
                            bottom: well.bottom - px(9),
                        };
                        let project = |x: i32| {
                            bar.left + ((bar.right - bar.left) as f32 * x as f32 / width as f32).round() as i32
                        };
                        rounded(dc, bar, p.border, p.border, px(6));
                        rounded(
                            dc,
                            RECT { left: project(x), right: project(x + thumb), ..bar },
                            p.accent,
                            p.accent,
                            px(6),
                        );
                    }
                    let max_scale = scale * if kind==7 { if expanded { 0.60 } else { 0.5 } } else { 0.74 };
                    paint_frame(dc,area,&frame,scale,max_scale,back,glow);
                }
            });
            let _ = BitBlt(target, 0, 0, w, h, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(dc);
            let _ = EndPaint(hwnd, &ps);
            #[cfg(test)]
            transition::FADE_TIMING.with(|m| m.borrow_mut().preview += preview_start.elapsed());
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// Render the selected family first. Use a Windows script font only when
// the family lacks the sample glyphs, so mixed-language text stays legible.
unsafe fn draw_font_sample(dc:HDC,well:RECT,settings:Settings,scale:f32,fg:Rgb,accent:Rgb) {
    let (a,b)=loc::samples(settings.lang);
    let mid=(well.top+well.bottom)/2;
    let size=(18.0*text_fonts::size_factor(settings.text_size)*scale).round().max(8.) as i32;
    let weight=text_fonts::weight(settings.text_weight,settings.text_mode!=3);
    let art=APPS.with(|v|v.try_borrow().ok()?.first()?.snap.art.as_ref().map(|a|a.palette));
    let ink=appearance::lyric_colors(appearance::text_palette(&settings,art),if lum(fg)>155. {(32,32,50)} else {(234,237,245)},false);
    let (fg,accent)=if settings.text_color==0 {(fg,accent)} else {(ink.word,ink.text)};
    let font=make_font(size,weight,text_fonts::face(settings.text_font).as_ref());
    let old=SelectObject(dc,HGDIOBJ(font.0));
    for (i,text) in [a,b].into_iter().enumerate(){
        let wide:Vec<_>=text.encode_utf16().collect();
        let mut indices=vec![0u16;wide.len()];
        let missing=GetGlyphIndicesW(dc,PCWSTR(wide.as_ptr()),wide.len() as i32,indices.as_mut_ptr(),GGI_MARK_NONEXISTING_GLYPHS)==u32::MAX
            || indices.iter().any(|g|*g==0xffff||*g==0);
        let fallback=missing.then(||{
            let face=match text.chars().next().unwrap_or(' ') {
                '\u{4e00}'..='\u{9fff}'=>"Microsoft YaHei UI",
                '\u{900}'..='\u{97f}'=>"Nirmala UI",
                _=>"Segoe UI"
            };
            let f=make_font(size,weight,face);
            SelectObject(dc,HGDIOBJ(f.0));f
        });
        let bounds=if i==0 {RECT{top:well.top+3,bottom:mid,..well}}else{RECT{top:mid,bottom:well.bottom-3,..well}};
        SetBkMode(dc,TRANSPARENT);
        SetTextColor(dc,color(if i==0{fg}else{accent}));
        let mut flags=DT_SINGLELINE|DT_CENTER|DT_VCENTER|DT_NOPREFIX;
        if i==0 && loc::resolve(settings.lang)==10 {flags|=DT_RTLREADING;}
        design::text(dc,text,bounds,if i==0{fg}else{accent},flags);
        if let Some(f)=fallback{SelectObject(dc,HGDIOBJ(font.0));del_font(f);}
    }
    SelectObject(dc,old);
    del_font(font);
}

unsafe fn paint_frame(dc: HDC, well: RECT, frame: &Buf, scale: f32, max_scale: f32, back: Rgb, glow: Option<&design::Glow>) {
    let px = |v:i32| (v as f32 * scale).round() as i32;
    let factor = ((well.right-well.left-px(12)) as f32/frame.w.max(1) as f32)
        .min((well.bottom-well.top-px(5)) as f32/frame.h.max(1) as f32).min(max_scale);
    let dw=(frame.w as f32*factor).round().max(1.0) as i32;
    let dh=(frame.h as f32*factor).round().max(1.0) as i32;
    let left=well.left+(well.right-well.left-dw)/2;
    let top=well.top+(well.bottom-well.top-dh)/2;
    blit_frame(dc, RECT {left,top,right:left+dw,bottom:top+dh},frame,back,glow);
}

unsafe fn blit_frame(dc: HDC, area: RECT, frame: &Buf, back: Rgb, glow:Option<&design::Glow>) {
    let data: Vec<u32> = frame
        .px
        .iter()
        .enumerate()
        .map(|(i,v)| {
            let a = v >> 24;
            let back=glow.map_or(back,|g| {
                let x=area.left+(i as i32%frame.w)*(area.right-area.left)/frame.w;
                let y=area.top+(i as i32/frame.w)*(area.bottom-area.top)/frame.h;
                g.color(x,y)
            });
            let inv = 255 - a;
            let r = ((v >> 16) & 255) + (back.0 as u32 * inv / 255);
            let g = ((v >> 8) & 255) + (back.1 as u32 * inv / 255);
            let b = (v & 255) + (back.2 as u32 * inv / 255);
            0xff000000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255)
        })
        .collect();
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: frame.w,
            biHeight: -frame.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = SetStretchBltMode(dc, HALFTONE);
    let _ = StretchDIBits(
        dc,
        area.left,
        area.top,
        area.right - area.left,
        area.bottom - area.top,
        0,
        0,
        frame.w,
        frame.h,
        Some(data.as_ptr() as *const c_void),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

#[cfg(test)]
mod hover_tests {
    use super::*;

    #[test]
    fn interrupted_switch_finishes_then_reverses_without_backlog() {
        let mut x=0.;
        for i in 0..5 {
            let on=i%2==0;
            assert!((switch_position(on,x,0.)-x).abs()<0.0001);
            x=switch_position(on,x,0.055);
        }
        assert_eq!(switch_position(true,x,0.4),1.);
        assert_eq!(switch_position(false,0.5,0.014),1.);
        assert_eq!(switch_position(false,0.5,0.39),0.);
    }
    #[test]
    fn every_click_in_a_five_press_burst_changes_the_toggle() {
        let hwnd=create_panel(HWND::default()).unwrap();
        refresh();
        let eq=||PANEL.with(|p|{
            let p=p.borrow();
            let b=p.as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Eq).unwrap();
            (b.hwnd,b.value)
        });
        let (button,initial)=eq();
        let mut states=Vec::new();
        unsafe {
            for i in 0..5 {
                send(button,if i%2==0{WM_LBUTTONDOWN}else{WM_LBUTTONDBLCLK},WPARAM(1),LPARAM(0x00100010));
                send(button,WM_LBUTTONUP,WPARAM(0),LPARAM(0x00100010));
                states.push(eq().1);
            }
            DestroyWindow(hwnd).unwrap();
        }
        assert_eq!(states,[1-initial,initial,1-initial,initial,1-initial]);
    }
    #[test]
    fn native_logo_clicks_preserve_visuals_and_settings(){
        let hwnd=create_panel(HWND::default()).unwrap();
        refresh();
        unsafe {
            let b=GetDlgItem(Some(hwnd),LOGO).unwrap();
            let mut r=RECT::default();GetClientRect(b,&mut r).unwrap();
            assert!(r.right>0&&r.bottom>0);
            let saved=values();let draft=draft_values();
            let panel_state=||PANEL.with(|p|{
                let p=p.borrow();let p=p.as_ref().unwrap();
                (p.page,p.diff_open,p.expanded_card,p.draft.count())
            });
            let before=panel_state();
            // Same native owner-draw button and stock down/up state; the logo's
            // drawing is deliberately static and never linked to the old sound.
            let render=|state:u32|{
                let surface=Surface::new(r.right,r.bottom).unwrap();
                let item=DrawItem{control_type:4,control_id:LOGO as u32,item_id:0,
                    action:1,state,hwnd:b,dc:surface.dc,rect:r,data:0};
                draw_control(LPARAM(&item as *const DrawItem as isize));
                let _=GdiFlush();
                std::slice::from_raw_parts(surface.bits,(r.right*r.bottom)as usize)
                    .iter().map(|p|*p&0xffffff).collect::<Vec<_>>()
            };
            let frame=render(0);
            assert!(frame.iter().copied().collect::<std::collections::HashSet<_>>().len()>10);
            for i in 0..20 {
                send(b,if i%2==0{WM_LBUTTONDOWN}else{WM_LBUTTONDBLCLK},WPARAM(1),LPARAM(0x00100010));
                assert_ne!(send(b,BM_GETSTATE,WPARAM(0),LPARAM(0)).0&4,0,"native button press {i}");
                assert_eq!(render(1),frame);
                send(b,WM_LBUTTONUP,WPARAM(0),LPARAM(0x00100010));
                assert_eq!(send(b,BM_GETSTATE,WPARAM(0),LPARAM(0)).0&4,0,"native button release {i}");
                assert_eq!(render(0),frame);
                assert_eq!(values(),saved);assert_eq!(draft_values(),draft);assert_eq!(panel_state(),before);
            }
            send(b,BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(send(b,BM_GETSTATE,WPARAM(0),LPARAM(0)).0&4,0);
            assert_eq!(render(0),frame);assert_eq!(values(),saved);assert_eq!(draft_values(),draft);assert_eq!(panel_state(),before);
            let mut after=RECT::default();GetClientRect(b,&mut after).unwrap();assert_eq!(r,after);
            println!("logo: 20 native down/up and double-click events + BM_CLICK; unchanged render, geometry, saved settings and draft");
            DestroyWindow(hwnd).unwrap();
        }
    }
    #[test]
    fn widget_variants_have_independent_tiles_at_all_scales() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            for scale in [0.75f32,1.,1.25,1.5,2.] {
                PANEL.with(|state|state.borrow_mut().as_mut().unwrap().scale=scale);
                UI_SCALE.with(|v|v.set(scale));
                rebuild();
                stage(Field::Text,3);
                stage(Field::Shape,0);
                refresh();
                PANEL.with(|state| {
                    let state=state.borrow();
                    let p=state.as_ref().unwrap();
                    let bounds=|window| {
                        let mut rc=RECT::default();
                        GetWindowRect(window,&mut rc).unwrap();rc
                    };
                    let selected=p.bindings.iter().find(|b|b.field==Field::Text).unwrap();
                    assert_eq!(selected.choices.len(),5);
                    assert_eq!(selected.item_text(2),loc::tr("Название"));
                    assert_eq!(selected.item_text(3),loc::tr("Исполнитель"));
                    assert_eq!(window_text(selected.choices[3].0),loc::tr("Исполнитель"));
                    let shapes=p.bindings.iter().find(|b|b.field==Field::Shape).unwrap();
                    assert_eq!(shapes.choices.len(),4);
                    assert_eq!(shapes.item_text(0),loc::tr("Скруглённая"));
                    for binding in [selected,shapes] {
                        for pair in binding.choices.windows(2) {
                            let a=bounds(pair[0].0);
                            let b=bounds(pair[1].0);
                            assert!((a.right - b.left) <= 1, "{scale}: {a:?} {b:?}");
                        }
                    }
                });
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    #[ignore = "requires a process-private registry hive and separate QA desktop"]
    fn native_autostart_registers_on_click_and_leaves_other_drafts_pending() {
        let dir = std::env::var_os("WAVEBAR_QA_HIVE_DIR").expect("private registry hive required");
        let marker = std::path::Path::new(&dir).join(format!("qa-{}.ready",std::process::id()));
        assert!(marker.is_file(), "do not run against the signed-in user's registry");
        crate::startup::with_private_hive(|| {
            assert!(!crate::startup::registered());
            let hwnd = create_panel(HWND::default()).unwrap();
            transition::switch(8);
            refresh();
            stage(Field::Fps,1);
            let toggle = PANEL.with(|s| s.borrow().as_ref().unwrap().bindings.iter()
                .find(|b| b.field==Field::Autostart).unwrap().hwnd);
            let draft = |f| PANEL.with(|s| s.borrow().as_ref().unwrap().draft.value(f,""));
            let shown = || PANEL.with(|s| s.borrow().as_ref().unwrap().bindings.iter()
                .find(|b| b.field==Field::Autostart).unwrap().value);
            assert_eq!(shown(),0);
            assert_eq!(draft(Field::Fps),Some(1));
            unsafe { send(toggle,BM_CLICK,WPARAM(0),LPARAM(0)); }
            assert!(crate::startup::registered(),"first native click must register the executable before Apply All");
            assert_eq!(shown(),1);
            assert_eq!(draft(Field::Autostart),None);
            assert_eq!(draft(Field::Fps),Some(1));
            unsafe { send(toggle,BM_CLICK,WPARAM(0),LPARAM(0)); }
            assert!(!crate::startup::registered(),"second native click must remove immediately");
            assert_eq!(shown(),0);
            assert_eq!(draft(Field::Fps),Some(1));
            unsafe { DestroyWindow(hwnd).unwrap(); }
        });
    }

    #[test]
    fn native_settings_caption_uses_two_part_release() {
        // The two visible parts are the product name and release, not a
        // translated section suffix that Windows would have to ellipsize.
        let version = format!("WaveBar {}", env!("WAVEBAR_RELEASE_DISPLAY"));
        assert_eq!(RELEASE_NAME, version);
        let display = version.as_str();
        assert_eq!(DISPLAY_RELEASE_NAME, display);

        struct RestoreLanguage(u32);
        impl Drop for RestoreLanguage {
            fn drop(&mut self) { LANG.store(self.0, Ordering::Relaxed); }
        }
        let _restore = RestoreLanguage(LANG.load(Ordering::Relaxed));
        let ids = loc::IDS;
        for (i,&id) in ids.iter().enumerate() {
            LANG.store(id, Ordering::Relaxed);
            let current = loc::current();
            let hwnd = create_panel(HWND::default()).expect("real settings HWND");
            let title = window_text(hwnd);
            assert_eq!(title,display,"native initial caption locale {id}");
            // Windows retains this exact text after an ordinary settings rebuild.
            let next=ids[(i+1)%ids.len()];
            LANG.store(next,Ordering::Relaxed);
            rebuild();
            let refreshed=window_text(hwnd);
            assert_eq!(refreshed,display,"native rebuilt caption locale {next}");
            unsafe { DestroyWindow(hwnd).unwrap(); }
            println!("[caption] saved_id={id} effective={current} initial={title:?} rebuilt_id={next} rebuilt={refreshed:?}");

            // Measure actual GDI text extents, not a fabricated Windows
            // thumbnail. 120 DIP is a conservative test text budget (not a
            // contractual shell width); 16-DIP Segoe UI semibold represents a
            // substantial title. The shell still chooses its physical layout.
            LANG.store(id,Ordering::Relaxed);
            let old_caption=format!("{display} — {}",loc::tr("Настройки"));
            unsafe {
                let dc=CreateCompatibleDC(None); assert!(!dc.0.is_null());
                for dpi in [96i32,120,144,168,192] {
                    let font=make_font((16*dpi+48)/96,600,"Segoe UI");assert!(!font.0.is_null());
                    let prior=SelectObject(dc,HGDIOBJ(font.0));
                    let width=|s:&str| {
                        let glyphs:Vec<u16>=s.encode_utf16().collect();
                        let mut size=SIZE::default();
                        assert!(GetTextExtentPoint32W(dc,&glyphs,&mut size).as_bool());
                        size.cx
                    };
                    let compact=width(display);
                    let previous=width(&old_caption);
                    let budget=120*dpi/96;
                    SelectObject(dc,prior);del_font(font);
                    assert!(compact>0 && compact<=budget && compact<previous,
                            "caption text budget {id}/{dpi}: {compact} vs {budget}, previous {previous}");
                    println!("[caption-width] locale={id} dpi={dpi} compactPx={compact} previousPx={previous} budgetPx={budget}");
                }
                let _=DeleteDC(dc);
            }
        }
    }

    #[test]
    fn native_dropdowns_follow_their_own_fields() {
        let hwnd = create_panel(HWND::default()).unwrap();
        unsafe {
            let mut checked = 0;
            for scale in [0.75f32, 1., 1.25, 1.5, 2.] {
                PANEL.with(|state| state.borrow_mut().as_mut().unwrap().scale=scale);
                UI_SCALE.with(|v| v.set(scale));
                rebuild();
                let controls = PANEL.with(|state| {
                    let state = state.borrow();
                    let p = state.as_ref().unwrap();
                    p.common.iter().chain(p.pages.iter().flatten()).copied().collect::<Vec<_>>()
                });
                for control in controls {
                    let mut class = [0; 32];
                    let n = GetClassNameW(control, &mut class) as usize;
                    if !String::from_utf16_lossy(&class[..n]).eq_ignore_ascii_case("ComboBox") {continue;}
                    let mut field = RECT::default();
                    GetWindowRect(control, &mut field).unwrap();
                    let mut popup = RECT::default();
                    send(control,CB_GETDROPPEDCONTROLRECT,WPARAM(0),LPARAM(&mut popup as *mut RECT as isize));
                    assert_eq!((popup.left,popup.right), (field.left,field.right),
                        "control {} at {scale}: {popup:?} {field:?}", GetDlgCtrlID(control));
                    checked+=1;
                }
            }
            DestroyWindow(hwnd).unwrap();
            println!("{checked} dropdown rectangles checked");
            assert!(checked>=100);
        }
    }

    #[test]
    #[ignore = "Open transparent native lists in a hidden test panel"]
    fn opened_dropdowns_stay_between_their_field_edges() {
        let hwnd = create_panel(HWND::default()).unwrap();
        unsafe {
            let controls = PANEL.with(|state| {
                let state = state.borrow();
                let p = state.as_ref().unwrap();
                p.bindings.iter().filter(|b| b.is_combo() && (b.page==0 || b.page==WORDS as usize || b.field==Field::Font))
                    .map(|b| (b.hwnd,b.field)).collect::<Vec<_>>()
            });
            for (control, field) in controls {
                let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
                GetComboBoxInfo(control,&mut info).unwrap();
                let list = info.hwndList;
                let flags = GetWindowLongW(list,GWL_EXSTYLE);
                SetWindowLongW(list,GWL_EXSTYLE,flags | WS_EX_LAYERED.0 as i32 | WS_EX_TRANSPARENT.0 as i32);
                SetLayeredWindowAttributes(list,COLORREF(0),0,LWA_ALPHA).unwrap();
                let mut button = RECT::default();
                let mut popup = RECT::default();
                GetWindowRect(control,&mut button).unwrap();
                send(control,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
                let dropped = send(control,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0;
                GetWindowRect(list,&mut popup).unwrap();
                if field==Field::Font {
                    let mut owner=RECT::default();
                    GetWindowRect(hwnd,&mut owner).unwrap();
                    let row=send(list,LB_GETITEMHEIGHT,WPARAM(0),LPARAM(0)).0 as i32;
                    let top=send(list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0;
                    send(list,WM_MOUSEWHEEL,WPARAM(((-120i16) as u16 as usize)<<16),LPARAM(0));
                    // A pixel viewport does not jump a row as soon as the wheel
                    // message arrives; verify the transient motion, then completion.
                    list_scroll::check_wheel_settle(list,top);
                    let after=send(list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0;
                    println!("Font popup {popup:?}, owner {owner:?}, item {row}, top {top} => {after}");
                    assert!(popup.bottom<=owner.bottom && popup.top>=owner.top && popup.bottom-popup.top <= 8*row+2*list_scroll::content_pad()+4);
                    assert!(after>top,"mouse wheel did not scroll the list");
                    list_scroll::check_drag(control,list,popup);
                }
                send(control,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));
                println!("{field:?}: [{}..{}] => [{}..{}]",button.left,button.right,popup.left,popup.right);
                assert_ne!(dropped,0);
                assert!(popup.bottom>popup.top);
                let gap=UI_SCALE.with(|v|(list_scroll::GAP_DIP*v.get()).round() as i32);
                assert!(popup.top==button.bottom+gap || popup.bottom==button.top-gap,"{field:?} {button:?} => {popup:?}");
                assert_eq!((popup.left,popup.right), (button.left,button.right), "{field:?}");
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn regression32_reentrant_preview_paint_is_retried() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            let child=PANEL.with(|p|p.borrow().as_ref().unwrap().preview);
            let mut message=MSG::default();
            PANEL.with(|p|{
                let _layout=p.borrow_mut();
                send(child,WM_PAINT,WPARAM(0),LPARAM(0));
            });
            let retry=PeekMessageW(&mut message,Some(hwnd),WM_LAYOUT,WM_LAYOUT,PM_REMOVE).as_bool();
            DestroyWindow(hwnd).unwrap();
            assert!(retry,"nested painting consumed the damaged region with no repaint");
        }
    }

    #[test]
    fn regression32_font_popup_is_shorter_than_the_settings_window() {
        let hwnd=create_panel(HWND::default()).unwrap();
        let combo=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Font).unwrap().hwnd);
        unsafe {
            let mut field=RECT::default();
            let mut owner=RECT::default();
            let mut popup=RECT::default();
            GetWindowRect(combo,&mut field).unwrap();
            GetWindowRect(hwnd,&mut owner).unwrap();
            send(combo,CB_GETDROPPEDCONTROLRECT,WPARAM(0),LPARAM(&mut popup as *mut RECT as isize));
            DestroyWindow(hwnd).unwrap();
            assert!(popup.bottom-popup.top <= owner.bottom-field.top,"list height {} available {}",popup.bottom-popup.top,owner.bottom-field.top);
        }
    }

    #[test]
    fn button_does_not_expose_a_partially_painted_row() {
        unsafe {
            let screen=Surface::new(590,36).unwrap();
            let rect=RECT{left:0,top:0,right:590,bottom:36};
            let item=DrawItem{control_type:4,control_id:0,item_id:0,action:1,state:0,
                hwnd:HWND::default(),dc:screen.dc,rect,data:0};
            fill(screen.dc,rect,(255,255,255));
            for _ in 0..100 {
                paint_button_frame(&item, |frame|{
                    fill(frame.dc,rect,(0,0,0));
                    assert_eq!(GetPixel(screen.dc,10,10),color((255,255,255)));
                    fill(frame.dc,RECT{right:100,..rect},(255,255,255));
                    fill(frame.dc,RECT{left:550,..rect},(0,200,100));
                });
                assert_eq!(GetPixel(screen.dc,560,12),color((0,200,100)));
                assert_eq!(GetPixel(screen.dc,300,12),color((0,0,0)));
            }
        }
    }

    #[test]
    fn gradient_picker_uses_native_draft_preview_and_all_supported_locales() {
        use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        let mut a=App::new();a.set.text_gradient=0;APPS.with(|v|v.borrow_mut().push(a));
        let panel=create_panel(HWND::default()).unwrap();transition::switch(2);refresh();
        let combo=PANEL.with(|v|v.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::TextGradient).unwrap().hwnd);
        unsafe{
            let count=send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize;
            assert_eq!(count,crate::word_gradient::NAMES.len());
            assert!(gradient_item_colors(send(combo,CB_GETITEMDATA,WPARAM(0),LPARAM(0)).0).is_none());
            let expected=crate::word_gradient::colors(3,[crate::word_gradient::FIRST_COLOR,crate::word_gradient::LAST_COLOR],None);
            assert_eq!(gradient_item_colors(send(combo,CB_GETITEMDATA,WPARAM(3),LPARAM(0)).0),Some(expected));
            let select=|idx|{send(combo,CB_SETCURSEL,WPARAM(idx),LPARAM(0));
                send(panel,WM_COMMAND,WPARAM(GetDlgCtrlID(combo) as usize|((CBN_SELENDOK as usize)<<16)),LPARAM(combo.0 as isize));refresh();};
            let first=GetDlgItem(Some(panel),COLOR_GRADIENT_FIRST).unwrap();
            let last=GetDlgItem(Some(panel),COLOR_GRADIENT_LAST).unwrap();
            let committed=values().0;
            assert!(!IsWindowEnabled(first).as_bool()&&!IsWindowEnabled(last).as_bool());
            for idx in 1..count{
                select(idx);
                assert_eq!(draft_values().0.text_gradient,idx as u32);
                assert_eq!(IsWindowEnabled(first).as_bool(),idx==2);
                assert_eq!(IsWindowEnabled(last).as_bool(),idx==2);
                assert_eq!(values().0,committed);
            }
            select(2);
            stage(Field::GradientFirst,0xF5BACD);stage(Field::GradientLast,0xB9AAFF);refresh();
            assert_eq!(gradient_item_colors(send(combo,CB_GETITEMDATA,WPARAM(2),LPARAM(0)).0),
                Some([appearance::rgb(0xF5BACD),appearance::rgb(0xB9AAFF)]));
            let draft=draft_values().0;
            let mut preview=SettingsPreview::new();let b=preview.render(draft,1.4,6);
            let mut preview=SettingsPreview::new();let z=preview.render(Settings{text_gradient:0,..draft},1.4,6);
            assert_ne!(b.px,z.px);
            let cancel=GetDlgItem(Some(panel),CANCEL_ALL).unwrap();send(cancel,BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(draft_values().0,committed);
            let apply=GetDlgItem(Some(panel),APPLY_ALL).unwrap();select(3);send(apply,BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(values().0.text_gradient,3);
            // The longest localized option must fit the native lane after swatch and arrow.
            for scale in [0.69f32,1.,1.25,1.5,2.]{
                let px=|n:f32|(scale*n).round().max(1.) as i32;
                let font=make_font(px(16.),400,text_fonts::fixed_face(22));
                let room=px(320.)-px(13.)-px(32.)-px(45.);
                for lang in [1,2,3,4,5,6,8,9]{
                    for key in crate::word_gradient::NAMES {
                        let label=loc::local(lang,key);
                        assert!(!label.is_empty());
                        assert!(mask_text_width(font,label)<=room,"{scale}: {label}");
                    }
                }
                del_font(font);
            }
            DestroyWindow(panel).unwrap();
        }
    }

    #[test]
    fn neighbouring_combo_focus_cannot_stamp_a_popup_row_over_the_field() {
        let panel=create_panel(HWND::default()).unwrap();
        transition::switch(2);
        let (a,b)=PANEL.with(|p|{let p=p.borrow();let p=p.as_ref().unwrap();
            let field=|f|p.bindings.iter().find(|x|x.field==f).unwrap().hwnd;
            (field(Field::Weight),field(Field::Color))
        });
        unsafe{
            let bounds=|hwnd|{let mut rect=RECT::default();GetWindowRect(hwnd,&mut rect).unwrap();rect};
            let before=(bounds(panel),bounds(a),bounds(b));
            let notify=|ctrl,ev:u32|send(panel,WM_COMMAND,WPARAM((GetDlgCtrlID(ctrl) as usize)|((ev as usize)<<16)),LPARAM(ctrl.0 as isize));
            for (old,new) in [(b,a),(a,b),(b,a),(a,b)] {
                send(old,WM_KILLFOCUS,WPARAM(new.0 as usize),LPARAM(0));
                send(new,WM_SETFOCUS,WPARAM(old.0 as usize),LPARAM(0));
                notify(old,CBN_DROPDOWN);notify(new,CBN_DROPDOWN);notify(old,CBN_CLOSEUP);
                assert_eq!(DROPPED.with(|v|v.get()),Some(new),"late close cleared the neighbour");
                notify(new,CBN_CLOSEUP);
                for ctrl in [old,new]{
                    let mut r=RECT::default();GetClientRect(ctrl,&mut r).unwrap();
                    let f=Surface::new(r.right,r.bottom).unwrap();
                    send(ctrl,WM_PRINTCLIENT,WPARAM(f.dc.0 as usize),LPARAM(0));
                    let pixels=||{let _=GdiFlush();std::slice::from_raw_parts(f.bits,(f.w*f.h) as usize).to_vec()};
                    let complete=pixels();
                    assert!(complete.iter().any(|c|*c!=complete[0]),"field print was empty");
                    for state in [0x1000,0x1010,0x1011] {
                        let item=DrawItem{control_type:3,control_id:GetDlgCtrlID(ctrl) as u32,item_id:0,action:1,state,
                            hwnd:ctrl,dc:f.dc,rect:RECT{left:3,top:3,right:r.right-21,bottom:r.bottom-3},data:0};
                        // Real HWND/parent dispatch; the offscreen target is a
                        // complete field before the synchronous owner-draw call.
                        send(panel,WM_DRAWITEM,WPARAM(item.control_id as usize),LPARAM(&item as *const DrawItem as isize));
                        assert!(pixels()==complete,"partial native selection modified the whole-field image");
                    }
                }
                assert_eq!((bounds(panel),bounds(a),bounds(b)),before);
            }
            DestroyWindow(panel).unwrap();
        }
    }

    #[test]
    fn feedback_button_moves_down_without_moving_the_rail_or_footer() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            let check=|| {
                let (scale,slack)=PANEL.with(|p|{let p=p.borrow();let p=p.as_ref().unwrap();(p.scale,p.extra_y)});
                let px=|n:i32|(n as f32 * scale).round() as i32;
                let mut origin=POINT::default();
                assert!(ClientToScreen(hwnd,&mut origin).as_bool());
                let bounds=|id| {
                    let child=GetDlgItem(Some(hwnd),id).unwrap();
                    let mut r=RECT::default();GetWindowRect(child,&mut r).unwrap();r
                };
                let group=(0..GROUPS.len()).map(|i|bounds(GROUP_START+i as i32)).max_by_key(|r|r.bottom).unwrap();
                let button=bounds(FEEDBACK);
                let footer=bounds(DIFF_VIEW);
                // v6's button started at 773. Move only this control by 16
                // logical pixels, allowing for independent integer rounding.
                assert!(((button.top-origin.y-px(773))-px(16)).abs()<=1);
                assert_eq!((button.left,button.right),(group.left,group.right));
                assert_eq!(button.bottom-button.top,px(46));
                assert_eq!(group.top-origin.y,px(*GROUP_Y.iter().max().unwrap()));
                assert_eq!(footer.top-origin.y,px(844+18)+slack);
                let footer_top=origin.y+px(844)+slack;
                assert!(button.top>group.bottom && footer_top-button.bottom>=px(9)-1);
            };
            check(); // Initial native control creation.
            for (w,h) in [(1000,616),(1504,926),(1000,1000),(1880,1158),(2256,1389),(3008,1852)] {
                // WM_SIZE relayout; covers the minimum, tall/narrow, and the
                // physical sizes corresponding to 100/125/150/200% scaling.
                SetWindowPos(hwnd,None,0,0,w,h,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                check();
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn font_list_uses_each_catalog_family() {
        let hwnd=create_panel(HWND::default()).unwrap();
        let combo=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Font).unwrap().hwnd);
        let catalog=text_fonts::catalog();
        let mut frame=Buf::new(318,33*catalog.len() as i32,0);
        unsafe {
            let surface=Surface::new(frame.w,frame.h).unwrap();
            let id=GetDlgCtrlID(combo);
            for (i,(font_id,_)) in catalog.iter().enumerate() {
                let data=send(combo,CB_GETITEMDATA,WPARAM(i),LPARAM(0)).0;
                assert_eq!(data as u32,*font_id+1);
                let top=33*i as i32;
                let item=DrawItem{control_type:3,control_id:id as u32,item_id:i as u32,action:1,state:if i==1{1}else{0},
                    hwnd:combo,dc:surface.dc,rect:RECT{top,left:0,right:frame.w,bottom:top+33},data:data as usize};
                draw_control(LPARAM(&item as *const DrawItem as isize));
            }
            let _=GdiFlush();
            for (i,dest) in frame.px.iter_mut().enumerate() {*dest=0xff000000|*surface.bits.add(i);}
            for row in frame.px.chunks_exact(33*frame.w as usize) {
                assert!(row.iter().any(|v|*v!=row[0]));
            }
            if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR") {
                crate::app_tests::save(std::path::PathBuf::from(dir).join("font-picker.bmp"),&frame);
            }
            DestroyWindow(hwnd).unwrap();
        }
    }


    #[test]
    #[ignore = "Checks live window visibility and first layout on a Windows desktop"]
    fn settings_visible_at_each_step_of_tab_switch_and_resize() {
        use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
        unsafe extern "system" fn observe(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,data:usize)->LRESULT {
            let result=DefSubclassProc(hwnd,msg,wp,lp);
            if msg==WM_SETREDRAW || msg==WM_SHOWWINDOW {
                if !IsWindowVisible(hwnd).as_bool() { *(data as *mut usize)+=1; }
            }
            if msg==WM_NCDESTROY { let _=RemoveWindowSubclass(hwnd,Some(observe),id); }
            result
        }
        unsafe {
            let _=SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hwnd=create_panel(HWND::default()).unwrap();
            SetWindowPos(hwnd,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
            transition::repaint(hwnd);
            let mut hidden=0usize;
            assert!(SetWindowSubclass(hwnd,Some(observe),33,&mut hidden as *mut usize as usize).as_bool());
            for group in [1,2,3,4,0,2] {
                transition::FADE_TIMING.with(|m| *m.borrow_mut() = Default::default());
                let t=Instant::now();
                send(GetDlgItem(Some(hwnd),GROUP_START+group).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
                eprintln!("tab {group}: {:?}, hidden {hidden}",t.elapsed());
                let mut msg=MSG::default();
                let mut frames=0;
                while t.elapsed()<Duration::from_millis(380) {
                    while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){
                        if msg.message==WM_TIMER && msg.wParam.0==transition::TIMER {frames+=1;}
                        DispatchMessageW(&msg);
                    }
                    if !transition::animating(){break}
                    std::thread::sleep(Duration::from_millis(4));
                }
                eprintln!("fade frames={frames}, elapsed {:?}",t.elapsed());
                transition::FADE_TIMING.with(|m| eprintln!("tab {group} stages {:?}, hidden {hidden}", m.borrow()));
                assert!(!transition::animating());
                assert_eq!(PANEL.with(|state|state.borrow().as_ref().unwrap().page),GROUPS[group as usize].1[0].0);
            }
            let mut stale=0;
            for (w,h) in [(2560,1392),(1280,926)] {
                let t=Instant::now();
                SetWindowPos(hwnd,None,0,0,w,h,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                let mut rc=RECT::default();
                let mut top=POINT::default();
                let _=ClientToScreen(hwnd,&mut top);
                GetWindowRect(GetDlgItem(Some(hwnd),CLOSE).unwrap(),&mut rc).unwrap();
                if (w-(rc.right-top.x)).abs()>56 {stale+=1;}
                eprintln!("resize {w} first right {} in {:?}",rc.right-top.x,t.elapsed());
                send(hwnd,WM_LAYOUT,WPARAM(0),LPARAM(0));
                let _=RedrawWindow(Some(hwnd),None,None,RDW_UPDATENOW|RDW_ALLCHILDREN);
                eprintln!("settled {:?}",t.elapsed());
            }
            DestroyWindow(hwnd).unwrap();
            assert_eq!((hidden,stale),(0,0),"main window hidden or stale first layout");
        }
    }

    #[test]
    #[ignore="Interactive resizing requires a Windows desktop"]
    fn live_corner_drag_keeps_one_complete_settings_frame() {
        unsafe {
            let _=SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hwnd=create_panel(HWND::default()).unwrap();
            let flags=SWP_NOZORDER|SWP_NOACTIVATE;
            SetWindowPos(hwnd,None,-28000,-28000,1590,944,flags).unwrap();
            transition::switch(2);
            stage(Field::Size,9);
            let expected=draft_values().0;
            let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
            transition::repaint(hwnd);
            send(hwnd,WM_ENTERSIZEMOVE,WPARAM(0),LPARAM(0));
            let mut timings=Vec::new();
            for (w,h) in [(1400,850),(1100,747),(1136,802),(1640,1012),(1252,824),(1724,1004)]{
                let mut next=RECT{left:-28000,top:-28000,right:-28000+w,bottom:-28000+h};
                send(hwnd,WM_SIZING,WPARAM(WMSZ_BOTTOMRIGHT as usize),LPARAM(&mut next as *mut RECT as isize));
                let now=Instant::now();
                SetWindowPos(hwnd,None,0,0,w,h,flags|SWP_NOMOVE).unwrap();
                timings.push(now.elapsed().as_millis());
                if matches!(w,1100|1640|1724) {
                    #[link(name="user32")]
                    extern "system" { fn PrintWindow(hwnd:HWND,dc:HDC,flags:u32)->i32; }
                    let snap=Surface::new(w,h).unwrap();
                    assert_ne!(PrintWindow(hwnd,snap.dc,3),0);
                    let _=GdiFlush();
                    let mut b=Buf::new(w,h,0);
                    for (i,p) in b.px.iter_mut().enumerate(){*p=*snap.bits.add(i)|0xff000000;}
                    if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR"){
                        crate::app_tests::save(std::path::PathBuf::from(dir).join(format!("drag-{w}.bmp")),&b);
                    }
                    // Titles, editor and footer must all have foreground ink.
                    for (start,end) in [(0,h/5),(h/3,2*h/3),(h*9/10,h)] {
                        let band=&b.px[(start*w) as usize..(end*w) as usize];
                        assert!(band.iter().filter(|&&p|p&0xffffff>0xaaaaaa).count()>60);
                        assert!(!band.chunks_exact(w as usize).any(|line|line.iter().all(|&p|p==0xff000000)));
                    }
                }
            }
            send(hwnd,WM_EXITSIZEMOVE,WPARAM(0),LPARAM(0));
            assert_eq!(expected,draft_values().0);
            let mut close=RECT::default();
            GetWindowRect(GetDlgItem(Some(hwnd),CLOSE).unwrap(),&mut close).unwrap();
            assert!((close.right+28000-1724).abs()<40);
            DestroyWindow(hwnd).unwrap();
            eprintln!("six live drag frames (ms): {timings:?}");
            timings.sort_unstable();
            assert!(timings[3]<65,"the settings layout fell behind the dragged edge");
        }
    }

    #[test]
    fn resize_preserves_controls_draft_and_scrollable_font_metrics() {
        let hwnd = create_panel(HWND::default()).unwrap();
        let child = |id| unsafe {GetDlgItem(Some(hwnd), id).unwrap()};
        let preview = child(7200);
        let button = child(MAXIMIZE);
        let combo = PANEL.with(|state| state.borrow().as_ref().unwrap().bindings.iter()
            .find(|b| b.field == Field::Font).unwrap().hwnd);
        stage(Field::Size, 6);
        let expected = draft_values().0;
        unsafe {
            for (w, h) in [(2560,1392),(1280,926),(1050,740),(1920,1032)] {
                transition::switch(WORDS);
                SetWindowPos(hwnd,None,0,0,w,h,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                transition::switch(2);
                assert_eq!(preview, child(7200));
                assert_eq!(button, child(MAXIMIZE));
                assert_eq!(expected, draft_values().0);
                assert_eq!(combo, child(GetDlgCtrlID(combo)));
                let mut field = RECT::default();
                let mut popup = RECT::default();
                let mut owner = RECT::default();
                GetWindowRect(hwnd, &mut owner).unwrap();
                GetWindowRect(combo, &mut field).unwrap();
                send(combo, CB_GETDROPPEDCONTROLRECT, WPARAM(0), LPARAM(&mut popup as *mut RECT as isize));
                assert_eq!((field.left, field.right), (popup.left, popup.right));
                assert!(field.left >= owner.left && field.right <= owner.right);
                let row = send(combo,CB_GETITEMHEIGHT,WPARAM(0),LPARAM(0)).0 as i32;
                assert_eq!(row,UI_SCALE.with(|v|(33.0*v.get()).round() as i32));
                assert!(popup.bottom-popup.top <= owner.bottom-field.top);
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn switch_settles_without_a_second_resize_or_reverse_step() {
        let hwnd = create_panel(HWND::default()).unwrap();
        let toggle = PANEL.with(|p| p.borrow().as_ref().unwrap().bindings.iter()
            .find(|b| b.field == Field::Eq).unwrap().hwnd);
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(toggle, &mut rect).unwrap();
            let surface = Surface::new(rect.right, rect.bottom).unwrap();
            let mut jumps = Vec::new();
            for on in [true, false] {
                PANEL.with(|p| p.borrow_mut().as_mut().unwrap().bindings.iter_mut()
                    .find(|b| b.hwnd == toggle).unwrap().value = usize::from(on));
                // Replay one release. Compare the painted track and knob after
                // the visible movement ends, including the first idle redraw.
                let pixels_at = |ms| {
                    let start = Instant::now() - Duration::from_millis(ms);
                    SWITCHES.with(|v| {
                        let mut map = v.borrow_mut();
                        map.insert(motion_id(toggle, true), (on, u8::from(!on) as f32, start));
                        map.insert(motion_id(toggle, false), (false, 1., start));
                    });
                    let item = DrawItem {control_type:4, control_id:GetDlgCtrlID(toggle) as u32,
                        item_id:0, action:1, state:0, hwnd:toggle, dc:surface.dc, rect, data:0};
                    draw_control(LPARAM(&item as *const DrawItem as isize));
                    let _ = GdiFlush();
                    let pixels = std::slice::from_raw_parts(surface.bits,(rect.right*rect.bottom) as usize);
                    pixels.chunks_exact(rect.right as usize)
                        .flat_map(|row|row[rect.right as usize-52..].iter().copied()).collect::<Vec<_>>()
                };
                let idle = pixels_at(1000);
                assert!(pixels_at(50) != idle);
                for ms in [180, 195, 205, 220, 250, 280, 310, 340, 360, 415, 430] {
                    if pixels_at(ms) != idle { jumps.push((on, ms)); }
                }
            }
            DestroyWindow(hwnd).unwrap();
            assert!(jumps.is_empty(), "changed after settling (on, ms): {jumps:?}");
        }
    }

    #[test]
    fn equalizer_animation_preserves_the_caption_when_reversed() {
        let hwnd=create_panel(HWND::default()).unwrap();
        let toggle=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter()
            .find(|b|b.field==Field::Eq).unwrap().hwnd);
        unsafe {
            let mut rect=RECT::default();
            GetClientRect(toggle,&mut rect).unwrap();
            let surface=Surface::new(rect.right,rect.bottom).unwrap();
            let split=rect.right-UI_SCALE.with(|v|(52.*v.get()).ceil() as i32);
            let mut caption=Vec::new();
            let mut frames=std::collections::HashSet::new();
            for i in 0..24 {
                let on=(i/6)%2==1;
                PANEL.with(|p|p.borrow_mut().as_mut().unwrap().bindings.iter_mut()
                    .find(|b|b.hwnd==toggle).unwrap().value=usize::from(on));
                SWITCHES.with(|v|if let Some(s)=v.borrow_mut().get_mut(&motion_id(toggle,true)){
                    s.2-=Duration::from_millis(32);
                });
                let item=DrawItem{control_type:4,control_id:GetDlgCtrlID(toggle) as u32,item_id:0,action:1,
                    state:u32::from(i%6==0),hwnd:toggle,dc:surface.dc,rect,data:0};
                draw_control(LPARAM(&item as *const DrawItem as isize));
                let _=GdiFlush();
                let pixels=std::slice::from_raw_parts(surface.bits,(rect.right*rect.bottom) as usize);
                let label:Vec<_>=pixels.chunks_exact(rect.right as usize)
                    .flat_map(|row|row[..split as usize].iter().copied()).collect();
                if i==0 {assert!(label.iter().any(|v|*v!=label[0]));caption=label;}
                else {assert!(caption==label,"caption changed at frame {i}");}
                frames.insert(pixels.chunks_exact(rect.right as usize)
                    .flat_map(|row|row[split as usize..].iter().copied()).collect::<Vec<_>>());
            }
            assert!(frames.len()>6);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn mouse_focus_does_not_add_dotted_borders() {
        let hwnd = create_panel(HWND::default()).unwrap();
        let toggle = PANEL.with(|s| s.borrow().as_ref().unwrap().bindings.iter()
            .find(|b| b.field==Field::Eq).unwrap().hwnd);
        unsafe {
            for control in [GetDlgItem(Some(hwnd),GROUP_START).unwrap(),toggle] {
                let mut rect=RECT::default();
                GetClientRect(control,&mut rect).unwrap();
                let draw = |state, keyboard| {
                    KEYBOARD_FOCUS.with(|v|v.set(keyboard));
                    let surface=Surface::new(rect.right,rect.bottom).unwrap();
                    let item=DrawItem{control_type:4,control_id:GetDlgCtrlID(control) as u32,item_id:0,action:1,state,
                        hwnd:control,dc:surface.dc,rect,data:0};
                    draw_control(LPARAM(&item as *const DrawItem as isize));
                    let _=GdiFlush();
                    std::slice::from_raw_parts(surface.bits,(rect.right*rect.bottom) as usize).to_vec()
                };
                let normal=draw(0,false);
                assert!(normal==draw(0x10,false),"mouse click drew a focus frame");
                assert!(normal!=draw(0x10,true),"keyboard focus must stay visible");
            }
            KEYBOARD_FOCUS.with(|v|v.set(false));
            DestroyWindow(hwnd).unwrap();
        }
    }
    #[test]
    fn settings_chrome_supports_drag_and_preserves_a_draft_on_resize() {
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            assert_eq!(window_text(hwnd),loc::title());
            let mut origin=POINT::default();
            let _=ClientToScreen(hwnd,&mut origin);
            let pt=LPARAM((((origin.y+14) as u16 as usize)<<16 | (origin.x+12) as u16 as usize) as isize);
            assert_eq!(send(hwnd,WM_NCHITTEST,WPARAM(0),pt).0,HTCAPTION as isize);
            stage(Field::Text,1);
            let expected=draft_values().0;
            SetWindowPos(hwnd,None,0,0,1032,740,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
            send(hwnd,WM_LAYOUT,WPARAM(0),LPARAM(0));
            assert_eq!(draft_values().0,expected);
            let mut client=RECT::default();
            GetClientRect(hwnd,&mut client).unwrap();
            assert_eq!((client.right,client.bottom),(1032,740));
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn single_click_options_and_sidebar_only_navigation() {
        let hwnd=create_panel(HWND::default()).unwrap();
        let combo=PANEL.with(|state|state.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Click).unwrap().hwnd);
        unsafe{assert_eq!(send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0,2);}
        assert_eq!(combo_text(combo,0),loc::tr("Пауза / продолжить"));
        assert_eq!(combo_text(combo,1),loc::tr("Ничего"));
        stage(Field::Click,1);
        assert!(!draft_values().0.toggle_on_click);
        unsafe {
            for id in [7013,7014,7016]{assert!(GetDlgItem(Some(hwnd),id).is_err());}
            for id in [GROUP_START,GROUP_START+1]{assert!(GetDlgItem(Some(hwnd),id).is_ok());}
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn language_lists_preserve_saved_ids_after_removing_entries() {
        let mut s=Settings::default();
        for (field,ids) in [(Field::Language,loc::IDS),(Field::TranslateTarget,lyrics::translate::TARGET_IDS)] {
            for (index,&id) in ids.iter().enumerate() {
                field.write(&mut s,&mut false,index as i32).unwrap();
                assert_eq!(if field==Field::Language{s.lang}else{s.translation.target},id);
                assert_eq!(field.value(&s,false),index as i32);
            }
        }
        assert_eq!(lyrics::translate::IDS.len(),lyrics::translate::NAMES.len());
        assert_eq!(lyrics::translate::TARGET_IDS.len(),lyrics::translate::TARGET_NAMES.len());
        assert_eq!(Settings::default().translation.target,lyrics::translate::FOLLOW_APP);
    }

    #[test]
    fn card_comparison_and_change_list_return_to_the_same_settings_page() {
        let hwnd = create_panel(HWND::default()).unwrap();
        let click = |id| unsafe {
            send(GetDlgItem(Some(hwnd), id).unwrap(), BM_CLICK, WPARAM(0), LPARAM(0));
        };
        transition::switch(WORDS);
        let shown = |id| unsafe { GetWindowLongW(GetDlgItem(Some(hwnd),id).unwrap(),GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
        click(GROUP_START+page_group(CARD) as i32);
        click(GROUP_START+page_group(CARD) as i32);
        assert!(PANEL.with(|p| p.borrow().as_ref().unwrap().expanded_card));
        assert!(!shown(101));
        let card_control=PANEL.with(|p|unsafe{ GetDlgCtrlID(p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Progress).unwrap().hwnd) });
        assert!(shown(card_control));
        click(DIFF_VIEW);assert!(shown(DIFF));assert!(!shown(card_control));
        assert_eq!(PANEL.with(|p|p.borrow().as_ref().unwrap().page),CARD);
        click(DIFF_VIEW);assert!(!shown(DIFF));assert!(shown(card_control));
        click(GROUP_START+page_group(WORDS) as i32);
        assert!(!shown(card_control));
        assert!(shown(101));
        click(DIFF_VIEW);
        assert!(shown(DIFF));
        assert!(!shown(101));
        click(DIFF_VIEW);
        assert!(!shown(DIFF));
        assert!(shown(101));
        unsafe { DestroyWindow(hwnd).unwrap(); }
    }

    #[test]
    #[ignore = "Export the settings window with a synthetic music session for visual checks"]
    fn export_settings_samples() {
        let directory = std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").unwrap());
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut app = SettingsPreview::new().app;
            let rect = RECT { left: 0, top: 0, right: 1920, bottom: 48 };
            app.taskbar = Some(placement::Taskbar {
                hwnd: HWND::default(),
                id: "sample".to_owned(),
                primary: true,
                rect,
                client: rect,
                monitor: rect,
                occupied: None, start_left: None, tray_left: Some(1680),
                dpi: 96,
                refresh_hz: 60,
                visible: true,
            });
            app.set.text_mode = 3;
            app.set.sync_mode = 0;
            app.set.ambient = 0;
            app.set.text_mode = 0;
            app.set.upcoming = 1;
            app.set.lyric_style = 3;
            app.set.text_size = 9;
            app.set.cover_shape = 1;
            app.set.ring=false;
            app.set.ui_theme = 1;
            app.set.text_font = 22;
            app.set.song_key=Some(5);
            app.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:00]Ночь зажигает огни"))));
            APPS.with(|v| v.borrow_mut().push(app));
            let hwnd = create_panel(HWND::default()).unwrap();
            SetWindowPos(hwnd, None, -28000, -28000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            LAST_SNAPSHOT.with(|v|*v.borrow_mut()=APPS.with(|apps|apps.borrow()[0].snap.clone()));
            stage(Field::Text,4);
            stage(Field::Shape,2);
            stage(Field::Ambient,1);
            refresh();
            let mut cases:Vec<_>=[0,13,CARD,4,5,WORDS,2,8,MONITORS,3,TRANSITIONS,SOURCE_PAGE,TIMING,TRANSLATION].into_iter().map(|page|(2u32,page)).collect();
            for language in [1,3,4,5,6,8,9] {for page in (0..PAGES as u32).filter(|&p|connections::page(p)==p) {cases.push((language,page));}}
            if std::env::var_os("WAVEBAR_QA_QUICK").is_some() { cases=vec![(2,0),(2,13),(2,CARD),(2,TRANSLATION),(2,MONITORS),(2,WORDS),(2,TIMING),(2,2),(2,3),(2,4),(2,8),(2,5),(2,6),(2,MODELS_PAGE),(2,SOURCE_PAGE),(6,0)]; }
            // Optional release evidence. No registry writes, media sessions or
            // model downloads; keep the normal screenshot baseline unchanged.
            let glow_sample=std::env::var_os("WAVEBAR_QA_GLOW").is_some();
            if glow_sample{cases=vec![(2,KARAOKE),(1,KARAOKE)];}
            if std::env::var_os("WAVEBAR_QA_HEADER").is_some(){cases=vec![(2,0),(2,CARD),(1,0),(1,CARD)];}
            if std::env::var_os("WAVEBAR_QA_CONNECTIONS").is_some(){cases=vec![(2,SOURCE_PAGE),(1,SOURCE_PAGE)];}
            let review_sample=std::env::var_os("WAVEBAR_QA_CHANGE_REVIEW").is_some();
            if review_sample{cases=vec![(2,0),(2,2),(1,0),(1,2)];}
            for (language,page) in cases {
                if LANG.load(Ordering::Relaxed)!=language{
                    LANG.store(language,Ordering::Relaxed);
                    APPS.with(|v|v.borrow_mut()[0].set.lang=language);
                    rebuild();
                    if language!=2 && language!=4 {
                        PANEL.with(|v| assert!(!v.borrow().as_ref().unwrap().draft.summary().contains("Шрифт")));
                    }
                }
                if matches!(page,TRANSLATION|MODELS_PAGE) {stage(Field::TranslateMode,2);}
                if glow_sample && page==KARAOKE{
                    stage(Field::Ambient,0);stage(Field::Gradient,0);stage(Field::SingleWord,1);
                    stage(Field::TextGlow,1);stage(Field::TextGlowMode,2);stage(Field::TextGlowRgb,0x71DFD2);
                    stage(Field::TextGlowIntensity,2);
                }
                if review_sample {
                    stage(Field::AutoWidth,0);
                    stage(Field::ManualWidth,MAXW.iter().position(|&w|w==800).unwrap() as i32);
                    stage(Field::Font,text_fonts::index(28) as i32);
                }
                if page==TIMING {stage(Field::SongOffset,150);}
                if page == SOURCE_PAGE {stage(Field::QueueMode,1);}
                if page == MONITORS {
                    stage(Field::Anchor, 1);
                    stage(Field::X, 76);
                }
                transition::switch(page);
                refresh();
                if review_sample && page==2 {
                    send(GetDlgItem(Some(hwnd),DIFF_VIEW).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
                }
                if page==MONITORS || page==2 {
                    let _=ShowWindow(hwnd,SW_SHOWMINNOACTIVE);
                    let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
                }
                // Pump messages so PrintWindow never captures a stale Windows ghost.
                let mut msg=MSG::default();
                let settle=Instant::now();
                loop {
                    while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){
                        let _=TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    // The isolated native screenshot panel has no app CLOCK. Drive
                    // the very same frame callback until the header has settled.
                    let header_sample=std::env::var_os("WAVEBAR_QA_HEADER").is_some();
                    if header_sample { motion_frame(); }
                    if settle.elapsed()>=Duration::from_millis(if header_sample{500}else{180}) {break;}
                    std::thread::sleep(Duration::from_millis(8));
                }
                PREVIEW.with(|v| v.borrow_mut().as_mut().unwrap().started = Instant::now()-Duration::from_secs_f32(1.81));
                transition::repaint(hwnd);
                let mut rc = RECT::default();
                GetClientRect(hwnd, &mut rc).unwrap();
                let mut frame = Buf::new(rc.right, rc.bottom, 0);
                let dc = GetDC(Some(hwnd));
                let mem = CreateCompatibleDC(Some(dc));
                let (bitmap, bits) = make_dib(mem, frame.w, frame.h).unwrap();
                let old = SelectObject(mem, HGDIOBJ(bitmap.0));
                #[link(name = "user32")]
                extern "system" {
                    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> i32;
                }
                let _=GdiFlush();
                #[link(name="dwmapi")]
                extern "system" { fn DwmFlush()->i32; }
                let _=DwmFlush();
                assert!(!IsIconic(hwnd).as_bool());
                // Check the very first frame, before a second capture could hide damage.
                assert_ne!(PrintWindow(hwnd,mem,3),0);
                let _ = GdiFlush();
                for (i, pixel) in frame.px.iter_mut().enumerate() {
                    *pixel = 0xff000000 | *bits.add(i);
                }
                if page==0 {
                    let mut r=RECT::default();
                    GetWindowRect(GetDlgItem(Some(hwnd),SEARCH).unwrap(),&mut r).unwrap();
                    let mut origin=POINT::default();
                    ClientToScreen(hwnd,&mut origin).ok().unwrap();
                    let pixel=|x:i32,y:i32|frame.px[((y-origin.y)*frame.w+x-origin.x) as usize];
                    let side=pixel(r.left-2,r.top);
                    for x in [r.left,r.right-1] {
                        for y in [r.top,r.bottom-1] {
                            assert_eq!(pixel(x,y),side,"search corner at {x},{y}");
                        }
                    }
                    assert_ne!(pixel(r.left+(r.right-r.left)/12,(r.top+r.bottom)/2),side);
                }
                let blank=frame.px.iter().filter(|&&px|px==0xff000000).count();
                if blank>=frame.px.len()/590{crate::app_tests::save(directory.join("failed.bmp"), &frame);}
                assert!(blank<frame.px.len()/590,"unpainted areas in {language}/{page}: {blank} black pixels");
                SelectObject(mem, old);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem);
                ReleaseDC(Some(hwnd), dc);
                let filename=if review_sample{format!("changes-{}-{}.bmp",if page==0{"field"}else{"list"},if language==2{"ru"}else{"en"})}else if glow_sample{format!("glow-karaoke-{}.bmp",if language==2{"ru"}else{"en"})}
                    else if language==2{format!("settings-{page}.bmp")}else{format!("ui-{language}-{page}.bmp")};
                crate::app_tests::save(directory.join(filename), &frame);
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn all_settings_fit_above_the_footer_and_translation_is_opt_in(){
        let hwnd=create_panel(HWND::default()).unwrap();
        PANEL.with(|state|{
            let state=state.borrow();
            let p=state.as_ref().unwrap();
            for b in p.bounds.iter().filter(|b|b.page.is_some()) {
                let bottom=b.y+if b.combo_height>0{b.combo_height}else{b.h};
                assert!(bottom<FOOTER_Y,"page {:?}, '{}' at {}..{}",b.page,window_text(b.hwnd),b.y,bottom);
            }
        });
        let s=Settings::default();
        assert_eq!(s.translation.mode,0);
        stage(Field::TranslateMode,2);
        stage(Field::TranslateSource(1),0);
        stage(Field::TranslateSource(8),1);
        stage(Field::TranslateTarget,3);
        let draft=draft_values().0.translation;
        assert_eq!(draft.sources,4|256);
        assert_eq!((draft.mode,draft.target),(2,3));
        assert_eq!(values().0.translation.mode,0);
        unsafe{DestroyWindow(hwnd).unwrap();}
    }

    #[test]
    fn one_editor_per_setting_and_batch_apply_cancel_across_pages() {
        let mut app = App::new();
        app.set.ambient = 0;
        app.set.ring = false;
        APPS.with(|v| v.borrow_mut().push(app));
        let hwnd = create_panel(HWND::default()).unwrap();
        let find = |field| {
            PANEL.with(|state| {
                let state = state.borrow();
                let p = state.as_ref().unwrap();
                let b = p.bindings.iter().find(|b| b.field == field).unwrap();
                (b.page as u32, b.hwnd)
            })
        };
        PANEL.with(|state| {
            let state = state.borrow();
            let p = state.as_ref().unwrap();
            for (i, b) in p.bindings.iter().enumerate() {
                assert!(!p.bindings[..i].iter().any(|a| a.field == b.field), "duplicate {:?}", b.field);
                assert!(!b.hwnd.0.is_null());
                if !b.check {
                    for index in 0..b.items {
                        let (demo, _) = option_preview(b.field, index, Settings::default()).unwrap();
                        if b.field==Field::Shape && index==3 {
                            assert!(!demo.cover && demo.show_text);
                        } else {assert_eq!(b.field.value(&demo, false), index as i32, "{:?}", b.field);}
                    }
                }
            }
        });
        let select = |field, n| unsafe {
            let (page, control) = find(field);
            transition::switch(page);
            send(control, CB_SETCURSEL, WPARAM(n), LPARAM(0));
            send(
                hwnd,
                WM_COMMAND,
                WPARAM(GetDlgCtrlID(control) as usize | ((CBN_SELCHANGE as usize) << 16)),
                LPARAM(control.0 as isize),
            );
        };
        let click = |control| unsafe {
            send(control, BM_CLICK, WPARAM(0), LPARAM(0));
        };
        let button = |id| unsafe { GetDlgItem(Some(hwnd), id).unwrap() };
        for (index, (_, pages)) in GROUPS.iter().enumerate() {
            click(button(GROUP_START + index as i32));
            assert_eq!(PANEL.with(|p| page_group(p.borrow().as_ref().unwrap().page)), index);
            for &(page, _) in *pages {
                transition::switch(page);
                assert_eq!(PANEL.with(|p| p.borrow().as_ref().unwrap().page), page);
            }
        }
        transition::switch(0);
        unsafe {
            click(button(SEARCH));
            SetWindowTextW(button(7310),w!("лкм")).unwrap();
            click(button(7311));
            assert_eq!(PANEL.with(|v|v.borrow().as_ref().unwrap().page),CARD);
            click(button(NAV_BACK));
            assert_eq!(PANEL.with(|v|v.borrow().as_ref().unwrap().page),0);
        }
        for (field, values) in [(Field::Text, &[3,2,4,0,1][..]), (Field::Shape, &[0,2,1][..])] {
            transition::switch(find(field).0);
            for &value in values {
                let tile = PANEL.with(|state| {
                    let state = state.borrow();
                    let b = state.as_ref().unwrap().bindings.iter().find(|b|b.field==field).unwrap();
                    b.choices.iter().find(|(_,v)|*v==value).unwrap().0
                });
                click(tile);
                assert_eq!(field.value(&draft_values().0,false),value as i32);
            }
        }
        click(button(CANCEL_ALL));
        transition::switch(find(Field::Obs).0);
        click(find(Field::Obs).1);
        assert!(draft_values().0.obs);
        assert!(!values().0.obs && obs::url().is_none());
        click(button(CANCEL_ALL));
        assert!(!draft_values().0.obs);
        transition::switch(2);
        let slider=button(TEXT_SLIDER);
        for size in [1,10,7] {
            unsafe {
                send(slider,TBM_SETPOS,WPARAM(1),LPARAM(size));
                send(hwnd,WM_HSCROLL,WPARAM(0),LPARAM(slider.0 as isize));
            }
            assert_eq!(draft_values().0.text_size,size as u32);
            assert_eq!(window_text(button(SIZE_VALUE)),format!("{size} / 10"));
            assert_eq!(values().0.text_size,7);
        }
        select(Field::QueueMode,2);
        assert_eq!(draft_values().0.queue_mode,2);
        assert_eq!(values().0.queue_mode,0);
        let mut demo=SettingsPreview::new();
        demo.render(draft_values().0,2.1,8);
        assert!(demo.app.hint_text.starts_with("Далее"));
        demo.render(values().0,2.1,8);
        assert!(!demo.app.hint_text.starts_with("Далее"));
        click(button(CANCEL_ALL));
        assert_eq!(draft_values().0.queue_mode,0);
        assert_eq!(draft_values().0.text_size,7);
        select(Field::CoverFx, 1);
        select(Field::Ambient, 1);
        assert_eq!(values().0.ambient, 0);
        assert_eq!(draft_values().0.cover_fx, 1);
        assert!(PANEL.with(|v|v.borrow().as_ref().unwrap().diff_text.contains("Звёздная пыль")));
        assert_eq!(values().0.cover_fx, 5);
        click(button(CANCEL_ALL));
        assert_eq!(draft_values().0, values().0);
        assert_eq!(values().0.ambient, 0);
        select(Field::Ambient, 1);
        select(Field::Font, text_fonts::index(28));
        select(Field::CoverFx, 2);
        click(find(Field::Ring).1);
        assert!(!values().0.ring);
        click(button(APPLY_ALL));
        assert!(values().0.ring);
        assert_eq!(values().0.text_font, 28);
        assert_eq!(values().0.cover_fx, 2);
        assert_eq!(PANEL.with(|v|v.borrow().as_ref().unwrap().diff_text.clone()), "Нет изменений");
        transition::switch(WORDS);
        click(button(100+TIMING as i32));
        assert_eq!(PANEL.with(|p|p.borrow().as_ref().unwrap().page),TIMING);
        APPS.with(|apps|apps.borrow_mut()[0].set.song_key=Some(1234));
        refresh();
        click(button(344));click(button(344));
        assert_eq!(draft_values().0.song_offset,100);
        assert_eq!(values().0.song_offset,0);
        APPS.with(|apps|apps.borrow_mut()[0].set.song_key=Some(5678));
        refresh();
        assert_eq!(draft_values().0.song_offset,0);
        unsafe {
            SetWindowTextW(button(7101), w!("-165")).unwrap();
        }
        assert_eq!(draft_values().0.lyrics_offset, -165);
        assert_eq!(values().0.lyrics_offset, 0);
        click(button(APPLY_ALL));
        assert_eq!(values().0.lyrics_offset, -165);
        select(Field::Ambient, 2);
        let theme_box=find(Field::UiTheme).1;
        display_theme(2);
        assert_eq!(UI_THEME.with(|v|v.get()),2);
        assert_eq!(values().0.ui_theme,1);
        assert_eq!(find(Field::UiTheme).1,theme_box);
        select(Field::UiTheme, 3);
        assert_eq!(draft_values().0.ui_theme, 3);
        assert_eq!(values().0.ui_theme, 3);
        assert_eq!(UI_THEME.with(|v|v.get()),3);
        select(Field::StripTheme,2);
        assert!(values().0.plate);
        select(Field::StripTheme,0);
        assert!(!values().0.plate);
        assert_eq!(values().0.ambient, 5);
        assert_eq!(draft_values().0.ambient, 6);
        click(button(CANCEL_ALL));
        assert_eq!(draft_values().0, values().0);

        transition::switch(TRANSITIONS);
        let entrance = find(Field::EntranceHint);
        assert!(values().0.entrance_hint);
        click(entrance.1);
        assert!(!draft_values().0.entrance_hint);
        assert!(values().0.entrance_hint);
        assert_eq!(PREVIEW.with(|p| p.borrow().as_ref().unwrap().kind), PREVIEW_ENTRANCE);
        click(button(CANCEL_ALL));
        assert!(draft_values().0.entrance_hint);

        transition::switch(0);
        let profile_list = button(profiles::SELECT);
        let one=unsafe{(0..send(profile_list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize)
            .find(|i|send(profile_list,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0==2).unwrap()};
        unsafe { send(profile_list, CB_SETCURSEL, WPARAM(one), LPARAM(0)); }
        let current = values().0;
        unsafe {
            send(hwnd, WM_COMMAND, WPARAM(profiles::SELECT as usize | ((CBN_SELENDOK as usize) << 16)),
                LPARAM(profile_list.0 as isize));
        }
        let preview = draft_values().0;
        assert!(preview.single_word);
        assert_eq!(preview.lyric_style, 4);
        assert!(preview.ring);
        assert_eq!(preview.lyrics_offset, current.lyrics_offset);
        assert_eq!(preview.queue_mode, current.queue_mode);
        assert_eq!(values().0, current);
        click(button(CANCEL_ALL));
        assert_eq!(draft_values().0, current);
        assert_ne!(unsafe{send(profile_list,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0},one as isize,"cancel must not advertise One Word after its fields reverted");
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn selecting_a_monitor_updates_its_controls_without_rebuilding_the_page() {
        APPS.with(|apps| {
            for (index, id) in ["primary", "second"].into_iter().enumerate() {
                let mut app = App::new();
                app.set.layout.x = index as i32 * 67;
                let rect = RECT { left: 0, top: 0, right: 1000, bottom: 40 };
                app.taskbar = Some(placement::Taskbar {
                    hwnd: HWND::default(),
                    id: id.into(),
                    primary: index == 0,
                    rect,
                    client: rect,
                    monitor: rect,
                    occupied: None, start_left: None, tray_left: None,
                    dpi: 96,
                    refresh_hz: 60,
                    visible: true,
                });
                apps.borrow_mut().push(app);
            }
        });
        let panel = create_panel(HWND::default()).unwrap();
        transition::switch(MONITORS);
        unsafe {
            let selector = GetDlgItem(Some(panel), MONITOR).unwrap();
            let notify = |code: u32| {
                send(
                    panel,
                    WM_COMMAND,
                    WPARAM(MONITOR as usize | ((code as usize) << 16)),
                    LPARAM(selector.0 as isize),
                )
            };
            notify(CBN_DROPDOWN);
            send(selector, CB_SETCURSEL, WPARAM(1), LPARAM(0));
            notify(CBN_SELCHANGE);
            assert_eq!(chosen_index(), 0);
            notify(CBN_SELENDOK);
            notify(CBN_CLOSEUP);
            send(panel, WM_SYNC_CONTROLS, WPARAM(0), LPARAM(0));
            assert_eq!(chosen_index(), 1);
            let visible=||APPS.with(|a|a.borrow().iter().map(|a|a.set.layout.enabled).collect::<Vec<_>>());
            assert_eq!(visible(),vec![false,true]);
            assert_eq!(GetDlgItem(Some(panel), MONITOR).unwrap(), selector);
            let x_edit=PANEL.with(|state| state.borrow().as_ref().unwrap().x_edit);
            assert_eq!(edit_number(x_edit),Some(69)); // existing raw 67, no migration
            assert_eq!(values().0.layout.x,67);
            SetWindowTextW(x_edit,w!("0")).unwrap();
            assert_eq!(draft_values().0.layout.x,placement::DEFAULT_X);
            assert_eq!(values().0.layout.x,67);
            PANEL.with(|state| assert!(state.borrow().as_ref().unwrap().draft.entries()
                .any(|(id,text)|id.field==Field::X && text.contains("69 px  →  0 px"))));
            send(GetDlgItem(Some(panel),210).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(draft_values().0.layout.x,-12);
            assert_eq!(edit_number(x_edit),Some(-10));
            send(GetDlgItem(Some(panel),211).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(edit_number(x_edit),Some(0));
            reset(true);
            refresh();
            assert_eq!(draft_values().0.layout.x,placement::DEFAULT_X);
            assert_eq!(edit_number(x_edit),Some(0));
            send(GetDlgItem(Some(panel),CANCEL_ALL).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
            assert_eq!(edit_number(x_edit),Some(69));
            assert_eq!(APPS.with(|apps|apps.borrow()[0].set.layout.x),0);
            assert_eq!(send(selector,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0,3);
            send(selector,CB_SETCURSEL,WPARAM(2),LPARAM(0));
            notify(CBN_SELENDOK);
            assert_eq!(visible(),vec![true,true]);
            send(selector,CB_SETCURSEL,WPARAM(0),LPARAM(0));
            notify(CBN_SELENDOK);
            assert_eq!(visible(),vec![true,false]);
            DestroyWindow(panel).unwrap();
        }
    }

    #[test]
    fn browsing_effects_changes_only_the_demo_copy() {
        let mut original = Settings::default();
        original.fx[1].effect = textfx::FADE;
        for (index, &(effect, _)) in effects::TEXT.iter().enumerate() {
            let (demo, kind) = option_preview(Field::Fx(1, 0), index, original).unwrap();
            assert_eq!(demo.fx[1].effect, effect);
            assert_eq!(demo.fx[0], original.fx[0]);
            assert_eq!(demo.lyrics_offset, 0);
            assert_eq!(kind, 0);
        }
        assert_eq!(original.fx[1].effect, textfx::FADE);
    }

    #[test]
    fn hover_automatically_chooses_the_relevant_demo() {
        let s = Settings::default();
        for (field, index, kind) in [
            (Field::Appear, 2, 1),
            (Field::Change, 3, 2),
            (Field::Idle, 4, 3),
            (Field::PauseDuration, 3, 4),
            (Field::MotionBlur, 3, 2),
            (Field::MarqSpeed, 2, 5),
        ] {
            assert_eq!(option_preview(field, index, s).unwrap().1, kind);
        }
    }

    #[test]
    fn previewing_visual_toggles_and_colors_does_not_change_other_settings() {
        let s = Settings::default();
        let (demo, _) = option_preview(Field::Cover, 0, s).unwrap();
        assert!(!demo.cover);
        assert!(s.cover);
        let (demo, _) = option_preview(Field::StripTheme, 3, s).unwrap();
        assert_eq!(demo.strip_theme, 3);
        assert_eq!(s.strip_theme, 0);
        assert_eq!(demo.ui_theme, s.ui_theme);
        assert!(option_preview(Field::Autostart, 1, s).is_none());
        assert!(option_preview(Field::ManualWidth, 999, s).is_none());
    }

    #[test]
    fn manual_width_picker_preserves_saved_preferences_except_legacy_230() {
        let base=Settings::default();assert_eq!(base.max_w,400);assert!(base.auto_width);
        assert_eq!(MAXW,[150,200,250,300,400,500,600,700,800,900,1000]);
        for (index,width) in MAXW.into_iter().enumerate() {
            let mut copy=base;let mut editing=false;
            Field::ManualWidth.write(&mut copy,&mut editing,index as i32).unwrap();
            assert_eq!(copy.max_w,width);assert_eq!(copy.max_w,saved_manual_width(copy.max_w));
            assert_eq!(Field::ManualWidth.value(&copy,editing),index as i32);
            assert_eq!(copy.auto_width,base.auto_width);assert_eq!(copy.layout,base.layout);
        }
        let old=Settings{max_w:saved_manual_width(230),..base};
        assert_eq!(old.max_w,250);assert_eq!(Field::ManualWidth.value(&old,false),2);
        assert_eq!(saved_manual_width(550),550);assert_eq!(saved_manual_width(2000),1000);
    }

    #[test]
    fn font_hover_previews_the_available_face_without_saving_the_selection() {
        let saved = Settings { text_font: 0, ..Settings::default() };
        for (index, (id, _)) in text_fonts::catalog().iter().enumerate() {
            let id=*id;
            let (demo, kind) = option_preview(Field::Font, index, saved).unwrap();
            assert_eq!(demo.text_font, id);
            assert_eq!(kind, 0);
            assert_eq!(demo.text_size, saved.text_size);
            assert_eq!(saved.text_font, 0);
            assert_eq!(Field::Font.value(&demo, false) as usize, index);
        }
        assert!(option_preview(Field::Font, 999, saved).is_none());
    }
}

#[cfg(test)]
#[test]
fn nested_preview_during_tab_switch_is_deferred() {
    assert!(preview_ready());
    PANEL.with(|p| {
        let _busy = p.borrow_mut();
        assert!(!preview_ready());
        let _ = values();
        let _ = draft_values();
    });
    APPS.with(|v| {
        let _busy = v.borrow_mut();
        assert!(!preview_ready());
        let _ = values();
    });
    PREVIEW.with(|v| {
        let _busy = v.borrow_mut();
        assert!(!preview_ready());
    });
    assert!(preview_ready());
}

#[cfg(test)]
mod sidebar_card_probe {
    use super::*;
    const IDS:[i32;3]=[GROUP_START,GROUP_START+8,GROUP_START+1];
    #[derive(Default)]
    struct Evidence {draws:[usize;3],frames:[Option<(i32,i32,Vec<u32>)>;3]}
    thread_local!{static TRACE:RefCell<Option<Evidence>>=const{RefCell::new(None)};}
    pub(super) unsafe fn accepted(item:&DrawItem,frame:&Surface,ok:bool){
        if item.control_type!=4||!ok{return}
        let Some(i)=IDS.iter().position(|&id|id==item.control_id as i32)else{return};
        TRACE.with(|t|if let Some(row)=t.borrow_mut().as_mut(){
            let _=GdiFlush();let pix=std::slice::from_raw_parts(frame.bits,(frame.w*frame.h)as usize).iter().map(|p|0xff000000|*p).collect();
            row.draws[i]+=1;row.frames[i]=Some((frame.w,frame.h,pix));
        });
    }
    fn reset(){TRACE.with(|t|*t.borrow_mut()=Some(Evidence::default()));}
    unsafe fn wait(ms:u64){
        let end=Instant::now()+Duration::from_millis(ms);let mut next=Instant::now();let mut m=MSG::default();
        while Instant::now()<end{
            for _ in 0..300{if !PeekMessageW(&mut m,None,0,0,PM_REMOVE).as_bool(){break}let _=TranslateMessage(&m);DispatchMessageW(&m);}
            if Instant::now()>=next{motion_frame();next=Instant::now()+Duration::from_millis(16);}
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    unsafe fn button(owner:HWND,id:i32)->HWND{GetDlgItem(Some(owner),id).unwrap()}
    unsafe fn rect(h:HWND)->RECT{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r}
    unsafe fn old_header(owner:HWND)->[bool;2]{[100,100+CARD as i32].map(|id|GetDlgItem(Some(owner),id).is_ok())}
    unsafe fn capture(owner:HWND,phase:&str)->bool{
        let exists=IDS.map(|id|GetDlgItem(Some(owner),id).ok());let mut good=[false;3];let mut colors=[0usize;3];
        let actual:Vec<_>=exists.iter().map(|h|h.map(|h|{
            let r=rect(h);let (w,he)=(r.right-r.left,r.bottom-r.top);let f=Surface::new(w,he).unwrap();let dc=GetDC(Some(h));
            let ok=BitBlt(f.dc,0,0,w,he,Some(dc),0,0,SRCCOPY).is_ok();let _=GdiFlush();ReleaseDC(Some(h),dc);
            let pixels=std::slice::from_raw_parts(f.bits,(w*he)as usize).iter().map(|p|0xff000000|*p).collect::<Vec<_>>();
            (r,pixels,ok&&IsWindowVisible(h).as_bool())
        })).collect();
        let draws=TRACE.with(|s|{let s=s.borrow();let s=s.as_ref().unwrap();for i in 0..3{if let Some((r,p,ok))=&actual[i]{
            colors[i]=p.iter().copied().collect::<std::collections::HashSet<_>>().len();
            good[i]=*ok&&colors[i]>10&&s.frames[i].as_ref().is_some_and(|(w,h,bytes)|*w==r.right-r.left&&*h==r.bottom-r.top&&bytes==p);
        }}s.draws});
        eprintln!("RAIL phase={phase} present={:?} accepted={draws:?} colors={colors:?} actual_exact={good:?} old_header={:?}",exists.map(|h|h.is_some()),old_header(owner));
        if let Some(dir)=std::env::var_os("WAVEBAR_QA_HEADER_TRACE_DIR"){
            let dir=std::path::PathBuf::from(dir);
            for i in 0..3{if let Some((r,p,_))=&actual[i]{let mut f=Buf::new(r.right-r.left,r.bottom-r.top,0);f.px.copy_from_slice(p);crate::app_tests::save(dir.join(format!("{phase}-rail-{i}-actual.bmp")),&f);}}
        }
        good==[true,true,true]&&old_header(owner)==[false,false]
    }
    fn state()->(u32,bool,bool,i32,usize){PANEL.with(|p|{let p=p.borrow();let p=p.as_ref().unwrap();(p.page,p.expanded_card,p.diff_open,p.preview_height(),sidebar::selected(p.page))})}
    fn mode()->Option<(u32,Instant)>{PREVIEW.with(|v|v.borrow().as_ref().map(|p|(p.kind,p.started)))}
    unsafe fn click(owner:HWND,id:i32){send(button(owner,id),BM_CLICK,WPARAM(0),LPARAM(0));}
    unsafe fn verify(owner:HWND,page:u32,phase:&str){
        let (actual,expanded,diff,height,selected)=state();assert_eq!(actual,page,"{phase}");assert!(!diff);assert_eq!(expanded,page==CARD);
        assert_eq!(height,if page==CARD{320}else{PREVIEW_H});assert_eq!(selected,page_group(page));assert!(capture(owner,phase),"{phase}: rail must render before hover, no old header");
    }
    #[test]
    #[ignore="Actual private desktop sidebar navigation and no duplicate header controls"]
    fn native_card_is_rail_page_without_header(){
        let old=LANG.load(Ordering::Relaxed);
        struct Restore(u32);impl Drop for Restore{fn drop(&mut self){LANG.store(self.0,Ordering::Relaxed);TRACE.with(|v|v.borrow_mut().take());}}
        let _restore=Restore(old);
        unsafe{
            let _=SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            for lang in [2u32,1,3,4,5,6,8,9]{
                LANG.store(lang,Ordering::Relaxed);reset();show(HWND::default());let owner=window().unwrap();wait(350);
                let tag=|phase:&str|format!("lang{lang}-{phase}");
                // The exact same oracle fails on the old UI at this point, before touching any pointer.
                let first=capture(owner,&tag("first-before-hover"));
                eprintln!("RAIL first old_widget_group={} old_card_group={} card_button_present={} lang={lang}",page_group(0),page_group(CARD),GetDlgItem(Some(owner),GROUP_START+8).is_ok());
                if !first||page_group(0)==page_group(CARD){DestroyWindow(owner).unwrap();panic!("header buttons must be absent and Card must exist as separate prepainted sidebar HWND");}
                let buttons=IDS.map(|id|button(owner,id));
                let labels=["Виджет","Карточка","Оформление"];
                for (i,h) in buttons.iter().copied().enumerate(){assert_eq!(window_text(h),loc::tr(labels[i]));assert_ne!(GetWindowLongW(h,GWL_STYLE)as u32&WS_TABSTOP.0,0);}
                assert_eq!(GetNextDlgTabItem(owner,Some(buttons[0]),false).unwrap(),buttons[1]);
                assert_eq!(GetNextDlgTabItem(owner,Some(buttons[1]),false).unwrap(),buttons[2]);
                let initial=buttons.map(|h|rect(h));assert!(initial[0].bottom<initial[1].top&&initial[1].bottom<initial[2].top);
                let saved=values();let draft=draft_values();
                click(owner,IDS[1]);wait(400);verify(owner,CARD,&tag("card-click"));assert_eq!(mode().unwrap().0,7);
                let unchanged=mode();click(owner,IDS[1]);wait(240);verify(owner,CARD,&tag("card-repeat"));assert_eq!(mode(),unchanged,"reselecting active Card must not restart/dismiss preview");
                click(owner,IDS[0]);wait(400);verify(owner,0,&tag("widget-return"));assert_eq!(mode().unwrap().0,0);
                // Direct switch exercises the actual immediate path without changing OS motion settings.
                transition::switch(CARD);wait(260);verify(owner,CARD,&tag("card-immediate"));transition::switch(0);wait(260);verify(owner,0,&tag("widget-immediate"));
                let card=buttons[1];let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(card));
                send(card,WM_KEYDOWN,WPARAM(0x20),LPARAM(1));send(card,WM_KEYUP,WPARAM(0x20),LPARAM(1));wait(400);verify(owner,CARD,&tag("card-space"));
                click(owner,IDS[0]);click(owner,IDS[2]);click(owner,IDS[1]);wait(430);verify(owner,CARD,&tag("fast-retarget"));
                click(owner,GROUP_START+page_group(WORDS)as i32);wait(400);verify(owner,WORDS,&tag("lyrics"));assert!(GetDlgItem(Some(owner),100+WORDS as i32).ok().is_some_and(|h|IsWindowVisible(h).as_bool()));
                click(owner,IDS[1]);wait(400);verify(owner,CARD,&tag("other-return"));
                click(owner,SEARCH);wait(100);assert!(finder::is_open());assert!(old_header(owner)==[false,false]);assert!(buttons.iter().copied().all(|h|IsWindowVisible(h).as_bool()));finder::close(owner);wait(180);verify(owner,CARD,&tag("search-close"));
                click(owner,SEARCH);SetWindowTextW(button(owner,7310),&HSTRING::from("На панели")).unwrap();click(owner,7311);wait(400);verify(owner,0,&tag("search-panel-alias"));click(owner,NAV_BACK);wait(400);verify(owner,CARD,&tag("search-back-card"));
                click(owner,IDS[0]);wait(300);click(owner,SEARCH);SetWindowTextW(button(owner,7310),&HSTRING::from(if lang==2{"Карточка"}else{"Card"})).unwrap();click(owner,7311);wait(440);verify(owner,CARD,&tag("search-card"));click(owner,NAV_BACK);wait(400);verify(owner,0,&tag("search-back-widget"));
                assert_eq!(values(),saved);assert_eq!(draft_values(),draft);assert_eq!(buttons.map(|h|rect(h)),initial);
                click(owner,IDS[1]);wait(360);let old_progress=draft_values().0;stage(Field::Progress,1-Field::Progress.value(&old_progress,false));refresh();let pending=draft_values();
                click(owner,DIFF_VIEW);wait(300);assert_eq!(state(),(CARD,false,true,PREVIEW_H,page_group(CARD)));assert!(IsWindowVisible(button(owner,DIFF)).as_bool());assert_eq!(draft_values(),pending);
                click(owner,DIFF_VIEW);wait(350);verify(owner,CARD,&tag("review-return-card"));assert_eq!(draft_values(),pending);assert_eq!(mode().unwrap().0,7);
                click(owner,DIFF_VIEW);wait(220);click(owner,IDS[1]);wait(350);verify(owner,CARD,&tag("review-card-reselect"));assert_eq!(draft_values(),pending);
                for (i,scale) in [0.85_f32,1.,1.25,1.5,2.].into_iter().enumerate(){
                    SetWindowPos(owner,None,0,0,(WIDTH*scale).round()as i32,(WH*scale).round()as i32,SWP_NOZORDER|SWP_NOACTIVATE).unwrap();wait(280);let actual=PANEL.with(|p|p.borrow().as_ref().unwrap().scale);eprintln!("RAIL scale requested={scale} actual={actual}");
                    verify(owner,CARD,&tag(&format!("resize-{i}")));let rr=buttons.map(|h|rect(h));assert!(rr[0].bottom<rr[1].top&&rr[1].bottom<rr[2].top);assert_eq!(rr[0].left,rr[1].left);assert_eq!(rr[1].left,rr[2].left);
                }
                assert_eq!(values(),saved);DestroyWindow(owner).unwrap();wait(40);
            }
        }
    }
}

// Native locale regression, kept independently of the broad text-trace probe.
#[cfg(test)]
mod locale_closeup_regression {
    use super::*;
    #[link(name="user32")]
    extern "system" {
        #[link_name="GetThreadDesktop"] fn locale_qa_desktop(tid:u32)->*mut c_void;
        #[link_name="GetUserObjectInformationW"] fn locale_qa_desktop_info(h:*mut c_void,i:i32,p:*mut c_void,n:u32,used:*mut u32)->i32;
        #[link_name="OpenInputDesktop"] fn locale_qa_input(flags:u32,inherit:i32,access:u32)->*mut c_void;
        #[link_name="CloseDesktop"] fn locale_qa_close(h:*mut c_void)->i32;
    }
    #[link(name="kernel32")]
    extern "system" {#[link_name="GetCurrentThreadId"] fn locale_qa_tid()->u32;}
    unsafe fn private_desktop(){
        let name=|h:*mut c_void|{let mut buf=[0u16;256];let mut used=0;assert!(!h.is_null()&&locale_qa_desktop_info(h,2,buf.as_mut_ptr().cast(),std::mem::size_of_val(&buf) as u32,&mut used)!=0);String::from_utf16_lossy(&buf[..buf.iter().position(|&x|x==0).unwrap_or(buf.len())])};
        let own=name(locale_qa_desktop(locale_qa_tid()));assert!(own.starts_with("WaveBar-QA-private-"));let input=locale_qa_input(0,0,1);if !input.is_null(){let actual=name(input);locale_qa_close(input);assert_ne!(actual,own);}
    }
    unsafe fn pump(ms:u64){let end=Instant::now()+Duration::from_millis(ms);while Instant::now()<end{let mut msg=MSG::default();for _ in 0..200{if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}assert_ne!(msg.message,WM_QUIT);let _=TranslateMessage(&msg);DispatchMessageW(&msg);}std::thread::sleep(Duration::from_millis(1));}}
    fn combo()->HWND{PANEL.with(|v|v.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::Language).unwrap().hwnd)}
    fn rendered()->u32{PANEL.with(|v|v.borrow().as_ref().unwrap().rendered_language)}
    unsafe fn assert_current(hwnd:HWND,lang:u32){
        assert_eq!(loc::current(),lang);assert_eq!(values().0.lang,lang);assert_eq!(rendered(),lang);assert_eq!(window_text(hwnd),DISPLAY_RELEASE_NAME,"taskbar caption must stay compact on language apply");
        for (id,key) in [(GROUP_START+2,"Тексты песен"),(GROUP_START+1,"Оформление"),(APPLY_ALL,"Применить всё"),(CANCEL_ALL,"Отменить всё"),(SEARCH,"Поиск    Ctrl + K")]{
            assert_eq!(window_text(GetDlgItem(Some(hwnd),id).unwrap()),loc::local(lang,key),"native label {id} {lang}");
        }
        let idx=loc::IDS.iter().position(|&id|id==lang).unwrap();assert_eq!(send(combo(),CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,idx as isize);
    }
    unsafe fn normal(hwnd:HWND,lang:u32){
        transition::switch(8);refresh();pump(22);let h=combo();let idx=loc::IDS.iter().position(|&id|id==lang).unwrap();let id=GetDlgCtrlID(h) as usize;
        send(h,CB_SETCURSEL,WPARAM(idx),LPARAM(0));send(hwnd,WM_COMMAND,WPARAM(id|((CBN_SELCHANGE as usize)<<16)),LPARAM(h.0 as isize));
        assert_eq!(draft_values().0.lang,lang);assert!(DROPPED.with(|v|v.get()).is_none());
        send(GetDlgItem(Some(hwnd),APPLY_ALL).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));pump(40);assert_current(hwnd,lang);
        eprintln!("[locale-closeup] ordinary {lang} rendered native controls current");
    }
    unsafe fn delayed(hwnd:HWND,lang:u32){
        transition::switch(8);refresh();pump(22);let h=combo();let idx=loc::IDS.iter().position(|&id|id==lang).unwrap();let id=GetDlgCtrlID(h) as usize;
        let rail=GetDlgItem(Some(hwnd),GROUP_START+2).unwrap();let old=rendered();let old_text=window_text(rail);
        let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));send(h,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert_eq!(DROPPED.with(|v|v.get()),Some(h));
        send(h,CB_SETCURSEL,WPARAM(idx),LPARAM(0));send(hwnd,WM_COMMAND,WPARAM(id|(9<<16)),LPARAM(h.0 as isize));assert_eq!(draft_values().0.lang,lang);
        // Controlled order, not a claim that a disabled Apply button can be
        // physically clicked: an already dispatched WM_COMMAND precedes the
        // native close. Never destroy the active list/subclass in that stack.
        send(hwnd,WM_COMMAND,WPARAM(APPLY_ALL as usize),LPARAM(GetDlgItem(Some(hwnd),APPLY_ALL).unwrap().0 as isize));
        assert_eq!(loc::current(),lang);assert_eq!(rendered(),old);assert_eq!(combo(),h);assert_eq!(window_text(rail),old_text);assert_eq!(window_text(hwnd),DISPLAY_RELEASE_NAME);assert_eq!(DROPPED.with(|v|v.get()),Some(h));
        // A late unrelated close must not clear the live list's pending locale.
        let other=GetDlgItem(Some(hwnd),profiles::SELECT).unwrap();send(hwnd,WM_COMMAND,WPARAM(GetDlgCtrlID(other) as usize|((CBN_CLOSEUP as usize)<<16)),LPARAM(other.0 as isize));
        send(hwnd,WM_SYNC_CONTROLS,WPARAM(0),LPARAM(0));assert_eq!(DROPPED.with(|v|v.get()),Some(h));assert_eq!(combo(),h);assert_eq!(rendered(),old);
        send(h,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));pump(80);assert!(DROPPED.with(|v|v.get()).is_none());assert_current(hwnd,lang);
        let fresh=combo();let fresh_rail=GetDlgItem(Some(hwnd),GROUP_START+2).unwrap();
        // Follow-up close refreshes must not rebuild another time.
        send(hwnd,WM_SYNC_CONTROLS,WPARAM(0),LPARAM(0));send(hwnd,WM_SYNC_CONTROLS,WPARAM(0),LPARAM(0));pump(20);assert_eq!(combo(),fresh);assert_eq!(GetDlgItem(Some(hwnd),GROUP_START+2).unwrap(),fresh_rail);
        transition::switch(WORDS);refresh();pump(20);assert_eq!(window_text(GetDlgItem(Some(hwnd),100+WORDS as i32).unwrap()),loc::local(lang,"Поиск текста"));
        let caption=PANEL.with(|v|v.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::LyricTiming).unwrap().caption);assert_eq!(window_text(caption),loc::local(lang,"Приоритет разметки"));
        eprintln!("[locale-closeup] delayed {old}->{lang} native close consumed once; wrong close ignored; rendered={}",rendered());
    }
    #[test]
    #[ignore="Actual private native locale apply/close ordering; synthetic settings only, no live playback"]
    fn native_language_rebuild_waits_for_matching_closeup_and_runs_once(){unsafe{
        private_desktop();LANG.store(2,Ordering::Relaxed);
        let mut app=App::new();app.set.lang=2;app.set.local_only=true;app.set.translation.mode=0;app.set.obs=false;app.set.layout.enabled=false;app.set.text_mode=0;app.snap=Snapshot::default();app.lookup=None;app.taskbar=None;
        LAST_SNAPSHOT.with(|v|*v.borrow_mut()=Snapshot::default());LAST_LOOKUP.with(|v|*v.borrow_mut()=None);APPS.with(|v|v.borrow_mut().push(app));assert!(requested_track().is_none());
        let hwnd=create_panel(HWND::default()).unwrap();let _=SetWindowPos(hwnd,Some(HWND_TOPMOST),40,40,1504,926,SWP_NOACTIVATE);let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);pump(40);
        // Start RU and make an ordinary accepted change into every available UI.
        for lang in [1u32,3,4,5,6,8,9,2]{normal(hwnd,lang);}
        delayed(hwnd,6);normal(hwnd,1);delayed(hwnd,8);
        assert!(requested_track().is_none());DestroyWindow(hwnd).unwrap();APPS.with(|v|v.borrow_mut().clear());
    }}
}
