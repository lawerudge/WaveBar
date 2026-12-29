//! Batch edits stay in the draft. Explicit live controls only apply their own fields.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Field {
    Fx(usize, u8),
    FxLoop,
    Size,
    Font,
    Weight,
    Color,
    TextRgb,
    TextGradient, GradientFirst, GradientLast,
    Shape,
    MarqSpeed,
    Tolerance,
    Expression,
    LyricStyle,
    LyricTiming,
    StrictMotion,
    SingleWord, LineRgb, WordRgb,
    TextGlow, TextGlowMode, TextGlowRgb, TextGlowIntensity,
    InkMode,
    InkStrength,
    QueueMode,
    NextLabel,
    LineMotion,
    Upcoming,
    EntranceHint,
    Text,
    AutoWidth,
    ManualWidth,
    LaneFraction,
    Cover,
    Ring,
    Eq,
    Hover,
    GameOverlay,
    Obs,
    Click,
    Progress,
    Buttons, CardOption(usize), Dual, Mirror, Service,
    Fps,
    Ambient,
    Holiday,
    Appear,
    Change,
    Duration,
    Idle,
    IdleDuration,
    Pause,
    PauseDuration,
    TranslateMode, TranslateTarget, TranslateOnline, TranslateSource(usize), TranslationPack,
    Priority,
    Anchor,
    Drag,
    Autostart,
    Language,
    UiTheme,
    StripTheme,
    Gradient,
    MotionBlur,
    BgSpeed,
    Density,
    BgSize,
    Brightness,
    BgColor,
    CoverFx,
    CoverSpeed,
    Orbits,
    Offset,
    SongOffset,
    LocalOnly,
    X,
    Y,
    StartColor,
    EndColor,
}

use crate::frame_clock::RATES;
#[cfg(test)] mod qa_rate_picker {
    use super::*;
    #[test] fn native_setting_round_trip() {
        let mut s=Settings::default();let mut editing=false;
        for (index,hz) in [0u32,60,144,240,360].into_iter().enumerate() {
            assert!(Field::Fps.write(&mut s,&mut editing,index as i32).is_some());
            assert_eq!(s.frame_limit,hz);
            assert_eq!(Field::Fps.value(&s,editing),index as i32);
        }
        assert!(Field::Fps.write(&mut s,&mut editing,5).is_none());
        assert_eq!(s.frame_limit,360);
    }
}
const DURATIONS: &[u32] = &[220, 420, 650, 900];
const IDLE: &[u32] = &[350, 650, 1000];
const PAUSE: &[u32] = &[200, 350, 500, 800];
const TOLERANCE: &[u32] = &[5, 12, 20, 30];

impl Field {
    fn per_monitor(self) -> bool {
        matches!(self, Self::Anchor | Self::X | Self::Y | Self::Drag)
    }

    pub(super) fn kind(self) -> u32 {
        use Field::*;
        match self {
            QueueMode | NextLabel => 8,
            Hover | Progress | Buttons | CardOption(_) => 7,
            Appear => 1,
            Change | Duration | MotionBlur => 2,
            Idle | IdleDuration => 3,
            Pause | PauseDuration => 4,
            MarqSpeed => 5,
            EntranceHint => PREVIEW_ENTRANCE,
            Dual | TranslateMode | TranslateTarget | TranslateOnline | Expression | LyricStyle | LyricTiming | SingleWord | LineRgb | WordRgb | TextGlow | TextGlowMode | TextGlowRgb | TextGlowIntensity | TextGradient | GradientFirst | GradientLast | InkMode | InkStrength | StrictMotion | LineMotion | Upcoming | Offset | SongOffset | Priority | Tolerance => 6,
            _ => 0,
        }
    }

    pub(super) fn value(self, s: &Settings, editing: bool) -> i32 {
        use Field::*;
        let index = |list: &[u32], v| list.iter().position(|&n| n == v).unwrap_or(0) as u32;
        (match self {
            Expression => s.expression,
            LyricStyle => s.lyric_style,
            StrictMotion => s.strict_motion as u32,
            SingleWord=>s.single_word as u32, LineRgb=>s.line_rgb, WordRgb=>s.word_rgb,
            TextGlow=>s.text_glow as u32, TextGlowMode=>s.text_glow_mode,
            TextGlowRgb=>s.text_glow_rgb, TextGlowIntensity=>s.text_glow_intensity,
            InkMode => s.ink_mode,
            InkStrength => s.ink_strength,
            QueueMode => s.queue_mode,
            NextLabel => s.next_label as u32,
            LineMotion => s.line_motion,
            Upcoming => s.upcoming,
            EntranceHint => s.entrance_hint as u32,
            LyricTiming => s.sync_mode,
            Text => {
                if s.show_text {
                    s.text_mode + 1
                } else {
                    0
                }
            }
            AutoWidth => s.auto_width as u32,
            LaneFraction => index(&[50, 75, 100], s.lane_fraction),
            ManualWidth => MAXW.iter().position(|v| *v == s.max_w).unwrap_or(2) as u32,
            Cover => s.cover as u32,
            Ring => s.ring as u32,
            Eq => s.eq as u32,
            Hover => s.hover_card as u32,
            GameOverlay => s.game_overlay as u32,
            Obs => s.obs as u32,
            Click => (!s.toggle_on_click) as u32,
            Progress => s.card_progress as u32,
            Buttons => s.card_buttons as u32,
            CardOption(i)=>(s.card_options>>i)&1, Dual=>s.dual as u32, Mirror=>s.mirror, Service=>s.service,
            Fps => index(RATES, s.frame_limit),
            Holiday => s.holiday,
            Ambient => effects::index(effects::AMBIENT, s.ambient) as u32,
            Appear => effects::index(effects::APPEAR, s.appear) as u32,
            Change => effects::index(effects::CHANGE, s.change) as u32,
            Duration => index(DURATIONS, s.duration),
            Idle => s.idle_behavior,
            IdleDuration => index(IDLE, s.idle_duration),
            Pause => s.pause_slide as u32,
            PauseDuration => index(PAUSE, s.pause_ms),
            TranslateMode => s.translation.mode,
            TranslateTarget => lyrics::translate::TARGET_IDS.iter().position(|&id| id == s.translation.target).unwrap_or(lyrics::translate::TARGET_IDS.len()-1) as u32,
            TranslateOnline => s.translation.online as u32,
            TranslationPack => s.translation_pack.unwrap_or(1),
            TranslateSource(i) => (s.translation.sources>>i)&1,
            Priority => [4,0,1,5,2,3].iter().position(|&id|id==s.lyrics_priority).unwrap_or(0) as u32,
            Anchor => s.layout.anchor,
            Drag => editing as u32,
            Autostart => crate::startup::registered() as u32,
            Language => loc::IDS.iter().position(|&id| id == s.lang).unwrap_or(0) as u32,
            UiTheme => appearance::theme_index(s.ui_theme),
            StripTheme => s.strip_theme,
            Gradient => s.gradient as u32,
            MotionBlur => s.motion_blur,
            Fx(l, 0) => effects::index(effects::TEXT, s.fx[l].effect) as u32,
            Fx(l, 1) => s.fx[l].speed,
            Fx(l, _) => s.fx[l].delay,
            FxLoop => s.fx_loop as u32,
            Size => s.text_size,
            Font => text_fonts::index(s.text_font) as u32,
            Weight => s.text_weight,
            Color => s.text_color,
            TextRgb => s.text_rgb,
            TextGradient => s.text_gradient,
            GradientFirst => s.gradient_first, GradientLast => s.gradient_last,
            Shape => s.cover_shape,
            MarqSpeed => s.marq_speed,
            Tolerance => index(TOLERANCE, s.tolerance),
            BgSpeed => s.bg_speed,
            Density => s.bg_density,
            BgSize => s.bg_size,
            Brightness => s.bg_brightness,
            BgColor => s.bg_color,
            CoverFx => s.cover_fx,
            CoverSpeed => s.cover_speed,
            Orbits => s.orbit_count,
            StartColor => s.custom_color,
            EndColor => s.custom_color_end,
            X => return s.layout.x,
            Y => return s.layout.y,
            SongOffset => return s.song_offset,
            LocalOnly => s.local_only as u32,
            Offset => return s.lyrics_offset,
        }) as i32
    }

    // One field, one assignment. Never turn a preview into a command or change
    // unrelated fields while composing a draft.
    pub(super) fn write(self, s: &mut Settings, editing: &mut bool, value: i32) -> Option<()> {
        use Field::*;
        let n = value.max(0) as u32;
        let i = n as usize;
        let on = n != 0;
        match self {
            Expression => s.expression = n.min(3),
            LyricStyle => s.lyric_style = n.min(5),
            StrictMotion => s.strict_motion=on,
            SingleWord=>s.single_word=on,LineRgb=>s.line_rgb=n&0xffffff,WordRgb=>s.word_rgb=n&0xffffff,
            TextGlow=>s.text_glow=on, TextGlowMode=>s.text_glow_mode=n.min(2),
            TextGlowRgb=>s.text_glow_rgb=n&0xffffff, TextGlowIntensity=>s.text_glow_intensity=n.min(2),
            InkMode => s.ink_mode=n.min(4),
            InkStrength => s.ink_strength=n.min(3),
            QueueMode => s.queue_mode=n.min(2),
            NextLabel => s.next_label=on,
            LineMotion => s.line_motion = n.min(4),
            Upcoming => s.upcoming = n.min(1),
            EntranceHint => s.entrance_hint = on,
            LyricTiming => s.sync_mode = n.min(3),
            Text => {
                s.show_text = on || !s.cover;
                if on {
                    s.text_mode = (n - 1).min(3);
                }
            }
            AutoWidth => s.auto_width = on,
            LaneFraction => s.lane_fraction = *[50, 75, 100].get(i)?,
            ManualWidth => s.max_w = *MAXW.get(i)?,
            Cover => { s.cover = on; if !on { s.show_text = true; } },
            Ring => s.ring = on,
            Eq => s.eq = on,
            Hover => s.hover_card = on,
            GameOverlay => s.game_overlay = on,
            Obs => s.obs = on,
            Click => s.toggle_on_click = n==0,
            Progress => s.card_progress = on,
            Buttons => s.card_buttons = on,
            CardOption(i)=>s.card_options=(s.card_options & !(1<<i))|((on as u32)<<i),
            Dual=>s.dual=on, Mirror=>s.mirror=n.min(2), Service=>s.service=n.min(7),
            Fps => s.frame_limit = *RATES.get(i)?,
            Holiday => s.holiday=n.min(5),
            Ambient => s.ambient = effects::AMBIENT.get(i)?.0,
            Appear => s.appear = effects::APPEAR.get(i)?.0,
            Change => s.change = effects::CHANGE.get(i)?.0,
            Duration => s.duration = *DURATIONS.get(i)?,
            Idle => s.idle_behavior = n.min(4),
            IdleDuration => s.idle_duration = *IDLE.get(i)?,
            Pause => s.pause_slide = on,
            PauseDuration => s.pause_ms = *PAUSE.get(i)?,
            TranslateMode => s.translation.mode=n.min(2),
            TranslateTarget => s.translation.target=lyrics::translate::TARGET_IDS.get(n as usize).copied().unwrap_or(lyrics::translate::FOLLOW_APP),
            TranslateOnline => s.translation.online=on,
            TranslationPack => s.translation_pack=Some(n.min(2)),
            TranslateSource(i) => s.translation.sources=(s.translation.sources & !(1<<i))|((on as u32)<<i),
            Priority => s.lyrics_priority = *[4,0,1,5,2,3].get(i)?,
            Anchor => s.layout.anchor = n.min(3),
            Drag => *editing = on,
            Autostart => {}
            Language => s.lang = loc::IDS.get(n as usize).copied().unwrap_or(0),
            UiTheme => s.ui_theme = appearance::theme_id(n),
            StripTheme => {s.strip_theme = n.min(7);s.plate=s.strip_theme!=0;},
            Gradient => s.gradient = on,
            MotionBlur => s.motion_blur = n.min(3),
            Fx(l, 0) => s.fx[l].effect = effects::TEXT.get(i)?.0,
            Fx(l, 1) => s.fx[l].speed = n.min(3),
            Fx(l, _) => s.fx[l].delay = n.min(4),
            FxLoop => s.fx_loop = on,
            Size => s.text_size = n.clamp(1,10),
            Font => s.text_font = text_fonts::catalog().get(i)?.0,
            Weight => s.text_weight = n.min(2),
            Color => s.text_color = n.min(3),
            TextRgb => s.text_rgb = n & 0xffffff,
            TextGradient => { if n>=crate::word_gradient::NAMES.len() as u32{return None} s.text_gradient=n; },
            GradientFirst => s.gradient_first=n&0xffffff, GradientLast => s.gradient_last=n&0xffffff,
            Shape if n==3 => { s.cover=false; s.show_text=true; },
            Shape => s.cover_shape = n.min(2),
            MarqSpeed => s.marq_speed = n.min(2),
            Tolerance => s.tolerance = *TOLERANCE.get(i)?,
            BgSpeed => s.bg_speed = n.min(4),
            Density => s.bg_density = n.min(3),
            BgSize => s.bg_size = n.min(3),
            Brightness => s.bg_brightness = n.min(3),
            BgColor => s.bg_color = n.min(5),
            CoverFx => s.cover_fx = n.min(6),
            CoverSpeed => s.cover_speed = n.min(4),
            Orbits => s.orbit_count = n.min(5),
            StartColor => s.custom_color = n & 0xffffff,
            EndColor => s.custom_color_end = n & 0xffffff,
            X => s.layout.x = placement::clamp_x(value),
            Y => s.layout.y = value.clamp(-1000, 1000),
            SongOffset => s.song_offset=value.clamp(-10000,10000),
            LocalOnly => s.local_only=on,
            Offset => s.lyrics_offset = value.clamp(-10000, 10000),
        }
        Some(())
    }
}

pub(super) fn option_preview(field: Field, index: usize, mut s: Settings) -> Option<(Settings, u32)> {
    if matches!(field, Field::Autostart | Field::Drag | Field::Obs) {
        return None;
    }
    if field==Field::Shape && index<3 {s.cover=true;}
    field.write(&mut s, &mut false, index.try_into().ok()?)?;
    Some((s, field.kind()))
}

struct Change {
    field: Field,
    monitor: Option<String>,
    value: i32,
    summary: String,
    before:i32,
}

impl Change {
    fn matches(&self, monitor: &str) -> bool {
        self.monitor.as_deref().is_none_or(|id| id == monitor)
    }
}

/// A selection survives list resorting, track changes and two monitors
/// editing the same property. Never undo by a transient list position alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChangeId { pub field:Field, pub monitor:Option<String> }

#[derive(Default)]
pub(super) struct Draft {
    changes: Vec<Change>,
}

impl Draft {
    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub(super) fn value(&self, field: Field, monitor: &str) -> Option<i32> {
        self.changes.iter().find(|c| c.field == field && c.matches(monitor)).map(|c| c.value)
    }

    fn set(&mut self, field: Field, monitor: &str, before: i32, value: i32, summary: String) {
        self.changes.retain(|c| c.field != field || !c.matches(monitor));
        if value != before {
            self.changes.push(Change {
                field,
                monitor: field.per_monitor().then(|| monitor.to_owned()),
                value,
                summary,
                before,
            });
        }
    }

    pub(super) fn overlay(&self, monitor: &str, (mut s, mut editing): (Settings, bool)) -> (Settings, bool) {
        for c in self.changes.iter().filter(|c| c.matches(monitor)) {
            c.field.write(&mut s, &mut editing, c.value);
        }
        (s, editing)
    }

    pub(super) fn entries(&self) -> impl Iterator<Item=(ChangeId,&str)> {
        self.changes.iter().map(|c|(ChangeId{field:c.field,monitor:c.monitor.clone()},c.summary.as_str()))
    }
    pub(super) fn same_ids(&self,ids:&[ChangeId])->bool {
        ids.len()==self.changes.len() && ids.iter().zip(&self.changes).all(|(id,c)|id.field==c.field && id.monitor==c.monitor)
    }
    pub(super) fn fields_for<'a>(&'a self,monitor:&'a str)->impl Iterator<Item=Field>+'a {
        self.changes.iter().filter(move |c|c.matches(monitor)).map(|c|c.field)
    }
    pub(super) fn remove(&mut self, id:&ChangeId, base:Settings)->bool {
        let n=self.changes.len();
        self.changes.retain(|c|c.field!=id.field || c.monitor!=id.monitor);
        if n==self.changes.len(){return false;}
        // Cover-only and text-only are a coupled choice: we never allow a
        // completely empty widget. Removing the prerequisite must not leave a
        // phantom diff (or re-hide the restored element). Other fields stay put.
        let other=match id.field{Field::Cover=>Field::Text,Field::Text=>Field::Cover,_=>return true};
        if let Some(desired)=self.value(other,"") {
            let actual=self.overlay("",(base,false)).0;
            let ignored=other.value(&actual,false)!=desired;
            let cancelled_again=id.field.value(&actual,false)!=id.field.value(&base,false);
            if ignored || cancelled_again {
                let mut without=base;let mut edit=false;
                for c in self.changes.iter().filter(|c|c.field!=other && c.matches("")){
                    c.field.write(&mut without,&mut edit,c.value);
                }
                if ignored || id.field.value(&without,false)==id.field.value(&base,false){
                    self.changes.retain(|c|c.field!=other);
                }
            }
        }
        true
    }
    pub(super) fn count(&self) -> usize { self.changes.len() }

    pub(super) fn summary(&self) -> String {
        if self.is_empty() {
            return loc::tr("Нет изменений").into();
        }
        let mut lines = vec![format!("{} · {}",loc::tr("Изменено параметров"),self.changes.len())];
        lines.extend(self.changes.iter().map(|c| c.summary.clone()));
        lines.join("\r\n\r\n")
    }
}

impl Panel {
    pub(super) fn track_changed(&mut self, key:Option<u64>)->bool {
        if self.edit_song == key {return false;}
        self.edit_song=key;
        self.draft.changes.retain(|c| c.field!=Field::SongOffset);
        true
    }

    pub(super) fn stage(&mut self, field: Field, value: i32, monitor: &str, (s, editing): (Settings, bool)) {
        if field==Field::Autostart {return;} // A preset or a batch must never register startup.
        if field==Field::SongOffset && (s.song_key.is_none() || s.song_key!=self.edit_song){return}
        let before = field.value(&s, editing);
        self.stage_from(field, value,monitor,before);
    }

    pub(super) fn clear_font_choice(&mut self) {
        self.draft.changes.retain(|c|c.field!=Field::Font);
    }

    pub(super) fn relabel_draft(&mut self){
        for c in std::mem::take(&mut self.draft.changes) {
            self.stage_from(c.field,c.value,c.monitor.as_deref().unwrap_or(""),c.before);
        }
    }

    fn stage_from(&mut self, field:Field,value:i32,monitor:&str,before:i32){
        let label = match field {
            Field::Size => "Размер текста",
            Field::X => "Смещение X",
            Field::Y => "Смещение Y",
            Field::Offset => "Сдвиг слов",
            Field::SongOffset => "Только эта песня",
            Field::TextRgb => "Цвет текста",
            Field::GradientFirst=>"Первый цвет градиента",Field::GradientLast=>"Второй цвет градиента",
            Field::TextGlowRgb=>"Свой цвет свечения",
            Field::TextGlowIntensity=>"Интенсивность свечения",
            Field::LineRgb=>"Цвет строки",Field::WordRgb=>"Активное слово",Field::Cover=>"Обложка",
            Field::StartColor => "Цвет начала",
            Field::EndColor => "Цвет конца",
            _ => self.bindings.iter().find(|b| b.field == field).map_or("", |b| b.label.as_str()),
        };
        let describe = |n: i32| match field {
            Field::X => format!("{} px",placement::display_x(n)),
            Field::Y => format!("{n} px"),
            Field::Size => format!("{n} / 10"),
            Field::Offset | Field::SongOffset => format!("{n:+} {}",loc::tr("мс")),
            Field::Cover=>loc::tr(if n==0{"Выкл."}else{"Показывать"}).to_owned(),
            Field::StartColor | Field::EndColor | Field::LineRgb | Field::WordRgb | Field::TextGlowRgb | Field::TextRgb | Field::GradientFirst | Field::GradientLast => format!("#{n:06X}"),
            _ => self
                .bindings
                .iter()
                .find(|b| b.field == field)
                .map(|b| {
                    if b.check {
                        if n == 0 {
                            loc::tr("Выкл.").to_owned()
                        } else {
                            loc::tr("Вкл.").to_owned()
                        }
                    } else {
                        b.item_text(n as usize)
                    }
                })
                .unwrap_or_default(),
        };
        let display = if field.per_monitor() {
            format!("{} {} · ",loc::tr("Экран"), self.monitor_ids.iter().position(|id| id == monitor).unwrap_or(0) + 1)
        } else {
            String::new()
        };
        let label=loc::tr(label);
        let summary = format!("{display}{label}\r\n{}  →  {}", describe(before), describe(value));
        self.draft.set(field, monitor, before, value, summary);
    }
}

pub(super) fn draft_values() -> (Settings, bool) {
    let saved = values();
    PANEL.with(|state| {
        state.try_borrow().ok().and_then(|p| p.as_ref().map(|p| p.draft.overlay(&p.monitor, saved))).unwrap_or(saved)
    })
}

/// Direct controls do not commit an unrelated profile or a pending batch.
pub(super) fn apply_live(fields: &[(Field, i32)]) {
    PANEL.with(|state| if let Some(p) = state.borrow_mut().as_mut() {
        p.draft.changes.retain(|c| !fields.iter().any(|&(f,_)| f==c.field));
    });
    let mut redraw=false;
    with_all(|a| {
        for &(field,value) in fields {
            if field.value(&a.set,a.editing)==value {continue;}
            if !matches!(field,Field::UiTheme|Field::StripTheme|Field::Gradient|Field::StartColor|Field::EndColor) {continue;}
            field.write(&mut a.set,&mut a.editing,value);
            #[cfg(not(test))]
            match field {
                Field::UiTheme => set_dword(SKEY,"SettingsTheme",a.set.ui_theme),
                Field::StripTheme => {
                    set_dword(SKEY,"StripTheme",a.set.strip_theme);
                    set_dword(SKEY,"Plate",a.set.plate as u32);
                }
                Field::Gradient => set_dword(SKEY,"Gradient",a.set.gradient as u32),
                Field::StartColor => set_dword(SKEY,"CustomColor",a.set.custom_color),
                Field::EndColor => set_dword(SKEY,"CustomColorEnd",a.set.custom_color_end),
                _ => {}
            }
            if field!=Field::UiTheme {redraw=true;}
        }
        if redraw {
            a.invalidate();
            a.place();
        }
    });
    if fields.iter().any(|&(f,_)|f==Field::UiTheme) {
        let theme=values().0.ui_theme;
        PANEL.with(|p| if let Some(p)=p.borrow_mut().as_mut(){p.ui_theme=theme;});
        display_theme(theme);
    }
    if redraw {refresh_clock();}
}

pub(super) fn stage(field: Field, value: i32) {
    if field==Field::Autostart {
        let Some(hwnd)=window() else {return;};
        let result=crate::startup::configure(value!=0,|other| unsafe {
            let text=format!("{}\n\n{}",loc::tr(crate::startup::REPLACE),other);
            popup::ask(hwnd,DISPLAY_RELEASE_NAME,&text,false)==IDYES
        });
        match result {
            Err(error)=>message(hwnd,error.message()),
            Ok(Some(crate::startup::Approval::Disabled | crate::startup::Approval::Unknown))=>message(hwnd,crate::startup::WINDOWS_STATE),
            _=>{}
        }
        return; // Windows registration is immediate, never part of Apply All / Undo All.
    }
    let saved = values();
    PANEL.with(|state| {
        if let Some(p) = state.borrow_mut().as_mut() {
            let monitor = p.monitor.clone();
            let shown = p.draft.overlay(&monitor, saved).0;
            if field==Field::Text && value==0 && !shown.cover {p.stage(Field::Cover,1,&monitor,saved);}
            if p.all_monitors && field.per_monitor() {
                APPS.with(|apps| for a in apps.borrow().iter() {
                    if let Some(bar)=&a.taskbar { p.stage(field,value,&bar.id,(a.set,a.editing)); }
                });
            } else {
                p.stage(field, value, &monitor, saved);
            }
            if field == Field::Cover && value == 0 && !shown.show_text {
                p.stage(Field::Text, 4, &monitor, saved);
            }
        }
    });
}

pub(super) fn reset(layout_only: bool) {
    let saved = values();
    PANEL.with(|state| {
        let mut state = state.borrow_mut();
        let Some(p) = state.as_mut() else {
            return;
        };
        let monitor = p.monitor.clone();
        let mut fields = vec![Field::Anchor, Field::X, Field::Y];
        if !layout_only {
            p.draft = Draft::default();
            fields.extend(p.bindings.iter().map(|b| b.field).filter(|f| !f.per_monitor() && !matches!(*f,Field::Autostart|Field::LocalOnly|Field::TranslateMode|Field::TranslateTarget|Field::TranslateOnline|Field::TranslateSource(_)|Field::TranslationPack)));
            // These have standalone controls; none of them has its own Binding.
            fields.extend([Field::Cover, Field::Size, Field::Offset, Field::StartColor, Field::EndColor, Field::TextRgb, Field::LineRgb, Field::WordRgb, Field::TextGlowRgb, Field::GradientFirst, Field::GradientLast]);
        }
        for f in fields {
            let default=f.value(&Settings::default(),false);
            if p.all_monitors && f.per_monitor() {
                APPS.with(|apps| for a in apps.borrow().iter() {
                    if let Some(bar)=&a.taskbar {p.stage(f,default,&bar.id,(a.set,a.editing));}
                });
            } else {p.stage(f,default,&monitor,saved);}
        }
    });
}

fn choose_full_in_draft(draft:&mut Draft){
    draft.changes.retain(|c|c.field!=Field::TranslationPack);
}

/// This action never calls batch Apply or saves a whole settings object.
pub(super) fn commit_full_pack_only()->bool {
    if !full_download::allowed(values().0,draft_values().0){return false;}
    #[cfg(not(test))]
    {
        set_dword(SKEY,"TranslationPackPresetV1",2);
        if reg_dword(SKEY,"TranslationPackPresetV1")!=Some(2){return false;}
    }
    if !lyrics::translate::resume_language_preparation(){return false;}
    with_all(|a|a.set.translation_pack=Some(2));
    PANEL.with(|state|if let Some(p)=state.borrow_mut().as_mut(){choose_full_in_draft(&mut p.draft);});
    update_translation();
    lyrics::translate::retry_full_preparation();
    refresh();
    true
}

pub(super) fn accept_preparation_choice(next:&mut Settings, mode_changed:bool, pack_changed:bool, target_changed:bool) {
    let enabling=mode_changed && next.translation.mode!=0;
    if enabling && next.translation_pack.is_none(){next.translation_pack=Some(1);}
    if next.translation_pack==Some(1) &&
        (pack_changed || target_changed || (enabling && next.translation_pack_target.is_none())) {
        next.translation_pack_target=Some(lyrics::translate::target_for_app(next.translation.target,next.lang));
    }
}

pub(super) fn commit() {
    let current=values().0.song_key;
    let mut changes = PANEL
        .with(|state| {
            let mut state = state.borrow_mut();
            let p = state.as_mut()?;
            p.track_changed(current);
            Some(std::mem::take(&mut p.draft))
        })
        .unwrap_or_default();
    if changes.is_empty() {
        return;
    }
    if let (Some(key),Some(n))=(current,changes.value(Field::SongOffset,"")){
        if !timing::save(key,n){
            changes.changes.retain(|c|c.field!=Field::SongOffset);
            stage(Field::SongOffset,n);
            if let Some(hwnd)=window(){message(hwnd,"Не удалось сохранить поправку для песни.");}
        }
    }
    if let Some(on)=changes.value(Field::Obs,"") {
        let main=with_app(|a|a.main).unwrap_or_default();
        let enable=on!=0;
        if !obs::configure(main,enable) || !persist_dword(SKEY,"ObsEnabled",on as u32) {
            if enable { obs::configure(main,false); }
            changes.changes.retain(|c|c.field!=Field::Obs);
            stage(Field::Obs,on);
            if let Some(hwnd)=window(){message(hwnd,OBS_ERROR);}
        } else if enable && obs::notice_pending() {
            // The server is metadata-only until the explicit session acknowledgment.
            if let Some(hwnd)=window(){obs::acknowledge_notice(ask_obs_rights(hwnd));}
        }
    }
    let previous_language=loc::current();
    if changes.value(Field::TranslateOnline,"")==Some(0) || changes.value(Field::TranslateMode,"")==Some(0){
        lyrics::translate::configure_online(false);
    }
    let previous=values();
    let (candidate,_)=changes.overlay("",previous);
    // Only an explicit change to translation or its network fallback can ask.
    // Previewing a draft, applying a visual profile, or updating never grants consent.
    let network_choice=if changes.value(Field::TranslateOnline,"")==Some(0){
        Some(crate::translation_consent::record(false))
    }else if (changes.value(Field::TranslateMode,"").is_some() ||
        changes.value(Field::TranslateOnline,"").is_some() ||
        changes.value(Field::LocalOnly,"")==Some(0)) && crate::translation_consent::needs_confirmation(candidate) {
        Some(crate::translation_consent::choose(window().unwrap_or_default()))
    }else{None};
    let mut reload = false;
    if (changes.value(Field::TranslationPack,"").is_some() ||
       changes.value(Field::TranslateMode,"").is_some_and(|v|v!=0)) && !lyrics::translate::resume_language_preparation(){
       if let Some(hwnd)=window(){message(hwnd,"Не удалось возобновить загрузку моделей.");}
    }
    if let Some(on)=changes.value(Field::LocalOnly,""){
        let key = "LocalLyricsOnly";
        if crate::persist_dword(crate::SKEY, key, on as u32)
            && crate::reg_dword(crate::SKEY, key) == Some(on as u32)
        {
            lyrics::set_local_only(on!=0);
            reload=true;
        } else {
            changes.changes.retain(|c| c.field != Field::LocalOnly);
            stage(Field::LocalOnly, on);
            if let Some(hwnd)=window(){message(hwnd,"Windows не сохранила режим поиска текста.");}
        }
    }
    with_all(|a| {
        let id = a.taskbar.as_ref().map_or("", |b| b.id.as_str());
        let (mut next, editing) = changes.overlay(id, (a.set, a.editing));
        if let Some(accept)=network_choice {crate::translation_consent::apply(&mut next,accept);}
        // Only an explicit Apply of the size-disclosed settings preset accepts
        // the new default. Card activation/migration remain light by default.
        accept_preparation_choice(&mut next,
            changes.value(Field::TranslateMode,"").is_some(),
            changes.value(Field::TranslationPack,"").is_some(),
            changes.value(Field::TranslateTarget,"").is_some());
        if next == a.set && a.editing == editing {
            return;
        }
        reload |= next.tolerance != a.set.tolerance;
        if next.fx != a.set.fx {
            restart_segs(&mut a.segs);
        }
        if next.idle_behavior != a.set.idle_behavior {
            a.departure = None;
        }
        if next.show_text != a.set.show_text {
            a.transition = None;
        }
        a.card_pinned = false;
        if next.queue_mode!=a.set.queue_mode || !next.show_text || next.local_only!=a.set.local_only || next.text_mode!=a.set.text_mode || next.translation!=a.set.translation {
            AHEAD.with(|plan| *plan.borrow_mut()=Default::default());
            a.next_teaser=None;
        }
        if !next.next_label { a.next_teaser=None; }
        a.editing = editing;
        a.set = next;
        if !id.is_empty() {
            a.set.save(id);
        }
        media::PRIORITY.store(next.service,Ordering::Relaxed);
        LANG.store(next.lang, Ordering::Relaxed);
        lyrics::TOLERANCE.store(next.tolerance, Ordering::Relaxed);
        a.invalidate();
        a.update_text();
        a.place();
        a.update_anim_timer();
    });
    if reload {
        PREPARED.set(false);
        LAST_LOOKUP.with(|v|*v.borrow_mut()=None);
        reload_lyrics();
    } else {
        refresh_lyrics_request();
    }
    if update_translation() {
        with_all(|a|{a.update_text();a.redraw_strip();});
    }
    if changes.value(Field::Dual,"").is_some(){crate::refresh_view();}
    refresh_clock();
    if previous_language!=loc::current() || changes.value(Field::LocalOnly,"").is_some(){
        if let Some(h)=window(){unsafe{let _=SetWindowTextW(h,&HSTRING::from(loc::title()));}}
        rebuild();
        return;
    }
    restart_preview(None);
    refresh();
}

pub(crate) fn confirm_close(hwnd: HWND) -> bool {
    if !PANEL.with(|v| v.borrow().as_ref().is_some_and(|p| !p.draft.is_empty())) {
        return true;
    }
    match unsafe {
        popup::ask(hwnd,loc::tr("WaveBar · Несохранённые изменения"),loc::tr("Применить изменения перед закрытием? «Нет» удалит черновик. «Отмена» вернёт вас к настройкам."),true)
    } {
        IDYES => {
            commit();
            PANEL.with(|v| v.borrow().as_ref().is_none_or(|p| p.draft.is_empty()))
        }
        IDNO => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test] fn review_undo_removes_only_impossible_cover_text_dependency(){
        let mut base=Settings::default();base.show_text=true;base.text_mode=3;base.cover=false;base.max_w=400;
        let key=|field|ChangeId{field,monitor:None};
        let mut d=Draft::default();
        for (f,n) in [(Field::Cover,1),(Field::Text,0),(Field::Font,1),(Field::ManualWidth,8)]{
            d.set(f,"",f.value(&base,false),n,format!("{f:?}"));
        }
        assert!(!d.overlay("",(base,false)).0.show_text);
        assert!(d.remove(&key(Field::Cover),base));
        assert!(d.value(Field::Cover,"").is_none() && d.value(Field::Text,"").is_none());
        let after=d.overlay("",(base,false)).0;
        assert!(after.show_text && !after.cover && after.max_w==800);
        assert_eq!(Field::Font.value(&after,false),1);
        // Reverse case: undo enabling text while a planned cover hide would leave nothing.
        base.cover=true;base.show_text=false;
        let mut d=Draft::default();d.set(Field::Text,"",0,4,"text".into());d.set(Field::Cover,"",1,0,"cover".into());
        assert!(d.remove(&key(Field::Text),base));assert!(d.is_empty());
    }

    #[test]
    fn prefetch_requires_informed_choice_and_only_translation_controls_can_enable_it() {
        let mut s=Settings::default();
        let mut editing=false;
        s.show_text=false;
        assert_eq!(Field::TranslationPack.value(&s,false),1,"new settings select the disclosed up-to-500-MB preset");
        assert_eq!(preparation_policy(s),(false,0,1));
        s.translation.mode=1;
        assert_eq!(preparation_policy(s),(false,0,1),"quick enable or migration alone cannot trigger a bulk transfer");
        s.show_text=true;s.text_mode=3;
        assert_eq!(preparation_policy(s),(true,0,1));
        s.show_text=false;
        accept_preparation_choice(&mut s,true,false,false);
        assert_eq!(s.translation_pack,Some(1));
        assert_eq!(s.translation_pack_target,Some(0));
        s.lang=5; // Changing the UI language alone must not download another pack.
        accept_preparation_choice(&mut s,false,false,false);
        assert_eq!(preparation_policy(s),(true,1,0));
        accept_preparation_choice(&mut s,false,false,true);
        assert_eq!(preparation_policy(s),(true,1,5));
        for preset in [1,2,0] {
            Field::TranslationPack.write(&mut s,&mut editing,preset).unwrap();
            assert_eq!(preparation_policy(s),(preset!=0,preset as u32,5));
            let mut off=s;off.local_only=true;
            assert_eq!(preparation_policy(off),(false,0,5));
            off=s;off.translation.mode=0;
            assert_eq!(preparation_policy(off),(false,0,5));
        }
    }
    #[test] fn direct_full_button_keeps_unrelated_drafts_and_respects_both_privacy_states(){
        let mut s=Settings::default();s.translation.mode=1;
        assert!(full_download::allowed(s,s));
        for local in [true,false] {let mut off=s;if local{off.local_only=true}else{off.translation.mode=0;}
            assert!(!full_download::allowed(s,off));assert!(!full_download::allowed(off,s));}
        let mut d=Draft::default();
        for (f,n) in [(Field::TranslationPack,1),(Field::Dual,1),(Field::TranslateTarget,5)] {
            d.set(f,"",0,n,String::new());
        }
        choose_full_in_draft(&mut d);
        assert!(d.value(Field::TranslationPack,"").is_none());
        assert_eq!(d.value(Field::Dual,""),Some(1));assert_eq!(d.value(Field::TranslateTarget,""),Some(5));
    }
    #[test]
    fn batch_commit_isolates_monitors() {
        let mut draft = Draft::default();
        let base = (Settings { ambient: 0, layout:Layout{x:0,..Layout::default()}, ..Settings::default() }, false);
        draft.set(Field::Ambient, "A", 0, 1, "dust".into());
        draft.set(Field::CoverFx, "B", 0, 1, "orbit".into());
        draft.set(Field::X, "B", 0, -60, "B".into());
        draft.set(Field::X, "A", 0, 42, "A".into());
        assert_eq!(draft.overlay("A", base).0.layout.x, 42);
        assert_eq!(draft.overlay("B", base).0.layout.x, -60);
        draft.set(Field::X, "A", 0, 0, "".into());
        assert_eq!(draft.changes.len(), 3);
        let all = std::mem::take(&mut draft);
        assert_eq!(all.overlay("A", base).0.ambient,5);
        assert!(draft.is_empty());
        assert_eq!(all.overlay("A", base).0.layout.x, 0);
        assert_eq!(all.overlay("B", base).0.cover_fx, 1);
        assert_eq!(all.overlay("B", base).0.layout.x, -60);
        assert_eq!(base.0.ambient, 0);
    }
}

#[test]
fn single_word_draft_toggle_preserves_all_selected_word_effects_and_glow_preferences() {
    for style in [0,1,2,3,4,5] {for glow in [false,true] {
        let mut s=Settings::default();s.lyric_style=style;s.expression=3;
        s.line_motion=4;s.text_glow=glow;s.text_glow_mode=2;
        s.text_glow_rgb=0x65d4ff;s.text_glow_intensity=2;
        let expected=s;let mut editing=false;
        for on in [true,false,true,false] {
            Field::SingleWord.write(&mut s,&mut editing,on as i32).unwrap();
            let desired=Settings{single_word:on,..expected};
            assert_eq!(s,desired,"One Word changes visibility only");
        }
    }}
}

#[test]
fn language_priority_control_preserves_all_previous_saved_ids() {
    for (ui,stored) in [4,0,1,5,2,3].into_iter().enumerate() {
        let mut s=Settings::default();Field::Priority.write(&mut s,&mut false,ui as i32).unwrap();
        assert_eq!(s.lyrics_priority,stored);assert_eq!(Field::Priority.value(&s,false),ui as i32);
    }
}
#[test]
fn full_reset_restores_cover_and_custom_colors_without_committing() {
    let mut app=App::new();app.set.cover=false;app.set.line_rgb=0x143256;app.set.word_rgb=0x984321;
    app.set.text_glow=true;app.set.text_glow_mode=2;app.set.text_glow_intensity=2;app.set.text_glow_rgb=0x234567;
    let original=app.set;
    APPS.with(|v|v.borrow_mut().push(app));
    let hwnd=create_panel(HWND::default()).unwrap();
    reset(false);
    let restored=draft_values().0;let standard=Settings::default();
    assert_eq!((restored.cover,restored.line_rgb,restored.word_rgb),(standard.cover,standard.line_rgb,standard.word_rgb));
    assert_eq!((restored.text_glow,restored.text_glow_mode,restored.text_glow_rgb,restored.text_glow_intensity),
        (standard.text_glow,standard.text_glow_mode,standard.text_glow_rgb,standard.text_glow_intensity));
    assert_eq!(values().0,original);
    unsafe{DestroyWindow(hwnd).unwrap();}
}
