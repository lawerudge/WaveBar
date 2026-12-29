use super::*;

// The original Win32 page IDs (0..14) remain valid for links and search.
// New topical pages are appended; these IDs are not saved field/option IDs.
pub(super) const WORDS:u32=1;
pub(super) const TRANSITIONS:u32=6;
pub(super) const MONITORS:u32=7;
pub(super) const TIMING:u32=10;
pub(super) const TRANSLATION:u32=11;
pub(super) const CARD:u32=12;
pub(super) const KARAOKE:u32=13;
pub(super) const BROWSER_PAGE:u32=14;
pub(super) const MODELS_PAGE:u32=15;
pub(super) const SOURCE_PAGE:u32=16;
pub(super) const OBS_PAGE:u32=17;
pub(super) const PAGES:usize=18;
pub(super) const GROUP_START:i32=120;
// Keep existing native rail IDs stable. Card is appended as ID 128 and
// takes the former Appearance slot; only Appearance moves down one row.
pub(super) const GROUP_Y:[i32;9]=[155,247,333,379,510,556,602,425,201];
pub(super) const RAIL_ORDER:[usize;9]=[0,8,1,2,3,7,4,5,6];
pub(super) const GROUPS:&[(&str,&[(u32,&str)])]=&[
    ("Виджет",&[(0,"На панели")]),
    ("Оформление",&[(2,"Шрифт и текст"),(5,"Обложка"),(4,"Фон"),(3,"Анимация текста"),(TRANSITIONS,"Переходы")]),
    ("Тексты песен",&[(WORDS,"Поиск текста"),(TIMING,"Синхронизация")]),
    ("Перевод",&[(TRANSLATION,"Языки"),(MODELS_PAGE,"Модели и резерв")]),
    ("Подключения",&[(SOURCE_PAGE,"Подключения")]),
    ("Экраны и игры",&[(MONITORS,"Экраны и игры")]),
    ("Программа",&[(8,"Программа")]),
    ("Караоке",&[(KARAOKE,"Караоке")]),
    ("Карточка",&[(CARD,"Карточка")]),
];

pub(super) fn page_group(page:u32)->usize {
    GROUPS.iter().position(|g|g.1.iter().any(|&(p,_)|p==connections::page(page))).unwrap_or(0)
}
/// Keep complete groups together when laying out the existing settings in two columns.
pub(super) fn page_position(page: usize, y: i32) -> (usize, i32) {
    let (first, split) = match page as u32 {
        TRANSLATION => (92, 544),
        MODELS_PAGE|OBS_PAGE|SOURCE_PAGE=>(92,494),
        WORDS => (82, 438),
        TIMING => (86, 315),
        2 => (92, 484),
        3 => (85, 421),
        4 => (84, 306),
        5 => (92, 384),
        TRANSITIONS => (264, 445),
        13 => (82,445),
        CARD => (92,330),
        BROWSER_PAGE => (92,320),
        9 => (92, 338),
        MONITORS => (92, 395),
        _ => (92, 296),
    };
    let dy=if page==CARD as usize {150} else {0};
    if y >= split { (1, dy+y - split) } else { (0, dy+(y - first).max(0)) }
}

impl Panel {
    pub(super) fn section(&mut self, title: &str, y: i32) {
        let translated = loc::tr(title);
        // Only legacy all-uppercase headings need sentence casing. Lowercasing
        // translated mixed-case titles destroys German nouns and acronyms.
        let text = if translated.chars().any(char::is_lowercase) { translated.to_owned() } else {
            let mut chars = translated.chars();
            chars.next().map(|first| first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()).unwrap_or_default()
        };
        self.control("STATIC", &text, SECTION, 28, y, 850, 25, 0);
    }
    fn note(&mut self, text: &str, y: i32) {
        self.label(text, 28, y, 840, 70.min(700 - y));
    }
    fn combos<T:AsRef<str>>(&mut self, title: &str, y: i32, field: Field, catalog: &[(u32, T)]) {
        self.combo(title, y, field, &catalog.iter().map(|e| e.1.as_ref()).collect::<Vec<_>>());
        if field==Field::Font {
            let hwnd=self.bindings.last().unwrap().hwnd;
            // Keep the stable font ID with the row, including user imports.
            unsafe {
                send(hwnd,CB_SETITEMHEIGHT,WPARAM(0),LPARAM(self.px(33) as isize));
                send(hwnd,windows::Win32::UI::Controls::CB_SETMINVISIBLE,WPARAM(8),LPARAM(0));
                for (i,(id,_)) in catalog.iter().enumerate() {
                    send(hwnd,CB_SETITEMDATA,WPARAM(i),LPARAM(*id as isize + 1));
                }
            }
        }
    }
    fn fx_group(&mut self, title: &str, y: i32, line: usize) {
        self.section(title, y);
        self.combos("Эффект", y + 32, Field::Fx(line, 0), effects::TEXT);
        self.combo(
            "Скорость",
            y + 72,
            Field::Fx(line, 1),
            &["Быстро · 250 мс", "Обычно · 450 мс", "Медленно · 700 мс", "Очень медленно · 1,1 с"],
        );
        self.combo(
            "Задержка",
            y + 112,
            Field::Fx(line, 2),
            &["Без задержки", "100 мс", "200 мс", "400 мс", "700 мс"],
        );
    }

    pub(super) fn build_page(&mut self, page: u32, s: &Settings) {
        use Field::*;
        match page {
            0 => {
                self.section("СОДЕРЖИМОЕ ПАНЕЛИ", 0);
                self.choices("Что показывать", 41, Text, &[
                    (4, "Слова"), (1, "Трек"), (2, "Название"), (3, "Исполнитель"), (0, "Обложка")
                ], true);
                self.check("Эквалайзер", 149, Eq);
                self.section("СТИЛЬ ОБЛОЖКИ", 214);
                self.button("Форма и положение обложки",LINK_COVER,28,254,840);
                self.column=1;
                self.section("ШИРИНА",0);
                self.check("По длине текста",41,AutoWidth);
                self.choices("Предел ширины",96,LaneFraction,&[(0,"50%"),(1,"75%"),(2,"100%")],false);
                let manual = MAXW.map(|width| format!("{width} px"));
                self.combo("Ширина текста вручную",149,ManualWidth,&manual.each_ref().map(String::as_str));
                self.section("Быстрые переходы",214);
                self.button("Наведение и левый клик",LINK_CLICK,28,254,840);
                self.button("Показ текста и цвет слов",LINK_WORD,28,307,840);
                self.button("Анимации появления",LINK_FX,28,360,840);
            }
            CARD => {
                self.section("Управление виджетом",92);
                self.check("Открывать при наведении",137,Hover);
                self.combo("Левый клик",189,Click,&["Пауза / продолжить","Ничего"]);
                self.label("Двойной клик по тексту открывает плеер.",28,234,840,46);
                self.section("Элементы плеера",330);
                self.check("Время и прогресс",370,Progress);
                self.check("Кнопки плеера",416,Buttons);
                self.check("Выбор перевода",462,CardOption(3));
                self.check("Перемешать",508,CardOption(1));
                self.check("Копировать",554,CardOption(2));
            }
            13=>{
                self.section("Показ текста",82);
                self.check("Одно слово",114,SingleWord);
                self.combo("Акценты на словах", 158, Expression, &["Выключены", "Мягкие", "Выразительные", "Яркие"]);
                self.combo("Анимация слов", 201, LyricStyle, word_effect::STYLES);
                self.combo("Только цвет · палитра",244,InkMode,&["Акцент обложки","Близкие оттенки","Противоположные цвета","Синий текст · красное слово","Свои цвета"]);
                self.button("Цвет строки",COLOR_LINE,28,336,416);
                self.button("Активное слово",COLOR_WORD,470,336,416);
                self.combo("Только цвет · контраст",286,InkStrength,&["Мягкий","Средний","Выраженный","Максимальный"]);
                self.section("ПЛАВНЫЕ ПЕРЕХОДЫ МЕЖДУ СТРОКАМИ",445);
                self.combo("Следующая строка", 493, Upcoming, &["Скрыть", "В конце текущей строки"]);
                self.check("Подсказка перед вступлением за 2 секунды", 545, EntranceHint);
                self.combo("Смена строк", 597, LineMotion, &["Выталкивание вверх", "Мягкий сдвиг", "Растворение", "Без перехода", "Справа налево · к обложке"]);
                self.check("Плавные переходы только при наличии Word Sync", 649, StrictMotion);
                self.section("Свечение",695);
                self.check("Свечение текста",728,TextGlow);
                self.combo("Цвет свечения",769,TextGlowMode,&["Белый","По обложке","Свой цвет"]);
                self.combo("Интенсивность",810,TextGlowIntensity,&["Мягкая","Средняя","Сильная"]);
                self.button("Свой цвет свечения",COLOR_GLOW,28,852,840);
            }
            TRANSLATION => {
                self.section("Перевод песен",92);
                self.combo("Переводить",128,TranslateMode,&["Выключено","Все песни","Выбранные языки"]);
                self.combo("На какой язык",171,TranslateTarget,lyrics::translate::TARGET_NAMES);
                self.check("Оригинал сверху, перевод снизу",227,Dual);
                self.label("Если локальной модели не хватит, сетевой резерв может отправить фрагменты текста в MyMemory. Выбор доступен во вкладке «Модели и резерв».",28,288,840,86);
                self.section("Языки оригинала",544);
                for (i,name) in lyrics::translate::NAMES.iter().enumerate(){
                    self.check(name,584+i as i32*42,TranslateSource(lyrics::translate::IDS[i] as usize));
                }
            }
            MODELS_PAGE => {
                self.section("Загрузка моделей",92);
                self.combo("Загрузка моделей",132,TranslationPack,&["Для текущей песни","Приоритетные · до 500 МБ","Все 9 языков · до 1,94 ГБ"]);
                self.control("STATIC",pack_contents::MODEL_NOTE,pack_contents::NOTE,28,pack_contents::NORMAL_Y,840,pack_contents::NORMAL_H,0);
                self.button("Загрузить все языковые пакеты",full_download::BUTTON,28,260,720);
                self.button("Удалить все языковые пакеты",model_storage::REMOVE,28,300,720);
                self.button("Установленные пакеты",model_storage::DETAILS,28,459,720);
                let (health,progress)=lyrics::translate::model_status();
                model_progress::build(self,progress);
                self.control("STATIC",&health,TRANSLATION_HEALTH,28,363,840,92,0);
                self.section("Сетевой перевод",494);
                self.check("Сетевой резерв (MyMemory)",540,TranslateOnline);
                self.label(pack_contents::NETWORK_NOTE,28,604,840,146);
            }
            WORDS => {
                self.section("ПОИСК И СИНХРОНИЗАЦИЯ", 82);
                self.combo("Приоритет разметки", 112, LyricTiming, lyrics::TIMING);
                self.combo(
                    "Язык текста",
                    153,
                    Priority,
                    &["Как в приложении","Язык песни", "English · затем оригинал", "Русский · затем оригинал", "日本語 · затем оригинал", "中文 · затем оригинал"],
                );
                self.combo(
                    "Допуск для строк",
                    194,
                    Tolerance,
                    &["±5 с · строго", "±12 с · рекомендуется", "±20 с", "±30 с"],
                );
                self.label("Версия Word Sync",28,240,310,25);
                self.control("COMBOBOX","",VERSIONS,350,235,398,278,
                    WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32 | 0x0010 | 0x0200);
                self.button("Найти",FIND_VERSIONS,762,235,128);
                self.label("Сохраняется сразу для этой песни.",28,276,840,35);
                self.section("ИСТОЧНИК ТЕКСТОВ", 438);
                self.check("Только локальные тексты", 467, LocalOnly);
                self.label("Если включить, WaveBar будет использовать только импортированные LRC/SRT и не будет искать тексты в интернете.",28,504,856,46);
                self.section("ТЕКУЩИЙ ТРЕК", 555);
                self.button("Загрузить LRC / SRT…", IMPORT, 28, 587, 420);
                self.button("Повторить поиск", RELOAD, 470, 587, 420);
                self.button("Папка текстов", FOLDER, 28, 629, 420);

                // The in-place note and Word Sync help belong next to the picker.
            }
            TIMING=>{
                self.section("ТЕКУЩИЙ ТРЕК",86);
                self.control("STATIC","",SONG_LABEL,28,119,845,25,0x4000|0x80);
                self.label("Только эта песня",28,168,310,25);
                let song=self.control("EDIT",&s.song_offset.to_string(),SONG_EDIT,350,163,398,30,WS_BORDER.0|WS_TABSTOP.0|ES_AUTOHSCROLL as u32);
                self.button("На 50 мс раньше",344,28,207,266);
                self.button("На 50 мс позже",343,316,207,266);
                self.button("Сбросить сдвиг",345,604,207,286);
                self.label("Поправка для песни прибавляется к общему сдвигу. Плюс показывает слова раньше, минус — позже.",28,254,856,55);
                self.section("ВСЕ ПЕСНИ",315);
                self.label("Сдвиг, мс · плюс — раньше",28,356,310,25);
                self.offset_edit=self.control("EDIT",&s.lyrics_offset.to_string(),7101,350,351,398,30,WS_BORDER.0|WS_TABSTOP.0|ES_AUTOHSCROLL as u32);
                unsafe {for edit in [song,self.offset_edit] { send(edit,windows::Win32::UI::Controls::EM_SETLIMITTEXT,WPARAM(6),LPARAM(0)); }}
                self.button("На 0,2 с раньше",341,28,395,266);
                self.button("На 0,2 с позже",340,316,395,266);
                self.button("Сбросить сдвиг",342,604,395,286);
                self.section("ИТОГОВЫЙ СДВИГ",478);
                self.control("STATIC","",TOTAL_LABEL,28,516,848,26,0);
                self.button("Сверить позицию плеера",RESYNC,28,568,416);
                self.button("Повторить пример",REPLAY_TIMING,472,568,416);
                self.note("Позиция сверяется автоматически. Ручная сверка также работает без паузы и сохраняет поправки.",621);
            }
            2 => {
                self.section("НАЧЕРТАНИЕ", 92);
                self.combos("Шрифт", 128, Font, &text_fonts::catalog());
                self.label("Размер текста",28,185,205,30);
                self.control("STATIC","",SIZE_VALUE,240,185,88,25,2);
                let slider=self.control("msctls_trackbar32","",TEXT_SLIDER,350,172,398,37,WS_TABSTOP.0|TBS_NOTICKS|TBS_NOTHUMB);
                unsafe {
                    send(slider,TBM_SETRANGE,WPARAM(1),LPARAM((10<<16)|1));
                    send(slider,TBM_SETPOS,WPARAM(1),LPARAM(s.text_size as isize));
                }
                self.label("1 · Маленький",350,212,190,24);
                self.control("STATIC","Большой · 10",0,552,212,196,24,2);
                self.combo("Насыщенность", 259, Weight, &["Обычная", "Название жирнее", "Весь текст жирнее"]);
                self.combo("Цвет текста",307,Color,&["Авто · цвет по обложке","По обложке","Контраст к обложке","Свой цвет"]);
                self.label("Свой цвет",28,358,310,25);
                self.button("Выбрать цвет",COLOR_TEXT,350,354,398);
                self.combo("Градиент",396,TextGradient,crate::word_gradient::NAMES);
                let gradient=self.bindings.last().unwrap().hwnd;
                unsafe {
                    for mode in 1..crate::word_gradient::NAMES.len() {
                        let data=gradient_item_data(mode as u32,[s.gradient_first,s.gradient_last]);
                        send(gradient,CB_SETITEMDATA,WPARAM(mode),LPARAM(data));
                    }
                }
                self.label("Цвета градиента",28,444,310,25);
                self.button("Первый цвет градиента",COLOR_GRADIENT_FIRST,350,440,192);
                self.button("Второй цвет градиента",COLOR_GRADIENT_LAST,556,440,192);
                self.section("ДЛИННЫЕ СТРОКИ", 484);
                self.combo("Скорость прокрутки", 522, MarqSpeed, &["Медленно", "Обычно", "Быстро"]);
                self.section("МОИ ШРИФТЫ",586);
                self.button("Добавить шрифт…",IMPORT_FONT,28,622,415);
                self.button("Лицензии шрифтов", FONT_LICENSES, 470, 622, 415);
                self.label("TTF, OTF, TTC, OTC, WOFF и WOFF2. Импорт сохраняется только в WaveBar. Для смены шрифта нажмите «Применить всё».",28,673,840,70);
                self.button("Google Fonts",FONT_SITE,28,757,420);
            }
            3 => {
                self.fx_group("НАЗВАНИЕ", 85, 0);
                self.fx_group("ИСПОЛНИТЕЛЬ", 253, 1);
                self.section("ПОВТОР",421);
                self.check("Повторять эффект «Волна»", 457, FxLoop);
                self.button("Анимация слов",LINK_KARAOKE,28,516,840);
            }
            4 => {
                self.section("ПОДЛОЖКА", 84);
                self.combo("Цвет подложки", 128, StripTheme, &["Система · прозрачная","Чёрный","Тёмный","Тёмно-фиолетовый","Белый","Светлый","Серый","Свой цвет"]);
                self.check("Мягкий градиент", 174, Gradient);
                self.label("Свой цвет", 28, 222, 310, 24);
                self.button("Начало…", COLOR_START, 350, 217, 192);
                self.button("Конец…", COLOR_END, 556, 217, 192);
                self.section("ПОСТОЯННАЯ АНИМАЦИЯ", 306);
                self.combos("Фоновый эффект", 340, Ambient, effects::AMBIENT);
                self.combo("Скорость движения", 382, BgSpeed, ambient::SPEED);
                self.combo("Плотность", 424, Density, ambient::DENSITY);
                self.combo("Размер", 466, BgSize, ambient::SIZES);
                self.combo("Яркость эффекта", 508, Brightness, ambient::BRIGHTNESS);
                self.combo("Палитра эффекта", 550, BgColor, ambient::COLORS);
                self.combo("Праздничная тема", 597, Holiday, &["Автоматически","Выключена","Новый год","День влюблённых","Весна","Хэллоуин"]);
                self.note("Авто · 24.12–08.01, 14.02, 08.03, 25–31.10. Затем возвращается ваш фон.",647);
            }
            5 => {
                self.section("ИЗОБРАЖЕНИЕ", 92);
                self.choices("Форма",132,Shape,&[(3,"Выкл."),(2,"Круг"),(1,"Квадрат"),(0,"Скруглённая")],false);
                self.combo("Положение обложки",190,Mirror,&["Автоматически","Слева","Справа"]);
                self.check("Контур прогресса вокруг обложки",240,Ring);
                self.button("Содержимое панели",LINK_WIDGET,28,306,840);
                self.section("ЭФФЕКТ ВОКРУГ ОБЛОЖКИ",384);
                self.combos("Эффект обложки",422,CoverFx,ambient::COVER);
                self.combo("Скорость эффекта",468,CoverSpeed,ambient::SPEED);
                self.combo("Спутники для «Орбит»",514,Orbits,&["1","2","3","4","5","6"]);
                self.label("Режим «Только текст» убирает обложку, значок, контур и эффекты. Карточка открывается с текста.",28,574,840,58);
                self.label("Эффект и контур прогресса следуют выбранной форме.",28,647,840,46);
            }
            TRANSITIONS => {
                self.section("НАЧАЛО И СМЕНА ТРЕКА", 264);
                self.combos("Появление музыки", 292, Appear, effects::APPEAR);
                self.combos("Смена трека", 330, Change, effects::CHANGE);
                self.combo("Длительность перехода", 368, Duration, &["220 мс", "420 мс", "650 мс", "900 мс"]);
                self.combo("Размытие движения", 406, MotionBlur, &["Выключено", "Деликатное", "Выраженное", "Кинематографичное"]);
                self.section("ПАУЗА",445);
                self.check("Скрывать текст на паузе и возвращать слева направо",475,Pause);
                self.combo("Уход и возврат текста",515,PauseDuration,&["200 мс","350 мс","500 мс","800 мс"]);
                self.section("ЗАВЕРШЕНИЕ",564);
                self.combo("Когда музыки нет",595,Idle,&["Мягкое исчезновение","Оставлять виджет","Скрывать сразу","Сдвиг с размытием","Уменьшение"]);
                self.combo("Время исчезновения",635,IdleDuration,&["350 мс","650 мс","1 секунда"]);
            }
            9|BROWSER_PAGE|SOURCE_PAGE|OBS_PAGE=>connections::build(self,page,s),
            MONITORS => {
                self.section("РАЗМЕЩЕНИЕ НА ЭКРАНЕ", 92);
                self.label("Монитор", 28, 133, 310, 28);
                let monitor = self.control(
                    "COMBOBOX",
                    "",
                    MONITOR,
                    350,
                    128,
                    398,
                    220,
                    WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32 | 0x0010 | 0x0200,
                );
                self.monitor_ids.clear();
                APPS.with(|apps| {
                    for (i, a) in apps.borrow().iter().enumerate() {
                        if let Some(b) = &a.taskbar {
                            let name = HSTRING::from(format!(
                                "{} {}{}",loc::tr("Монитор"),
                                i + 1,
                                if b.primary { format!(" · {}",loc::tr("основной")) } else { String::new() }
                            ));
                            unsafe {
                                send(monitor, CB_ADDSTRING, WPARAM(0), LPARAM(name.as_ptr() as isize));
                            }
                            self.monitor_ids.push(b.id.clone());
                        }
                    }
                });
                let count = self.monitor_ids.len();
                if count > 1 {
                    let name = HSTRING::from(loc::tr(if count==2 {"Оба монитора"} else {"Все мониторы"}));
                    unsafe { send(monitor, CB_ADDSTRING, WPARAM(0), LPARAM(name.as_ptr() as isize)); }
                }
                let index = if count > 1 && self.all_monitors {count}
                    else {self.monitor_ids.iter().position(|id| *id == self.monitor).unwrap_or(0)};
                unsafe {
                    send(monitor, CB_SETCURSEL, WPARAM(index), LPARAM(0));
                }
                self.label("Виджет переместится сразу.",28,169,840,38);
                self.combo("Привязка", 222, Anchor, &["Рядом с треем", "Левый край", "Центр", "Правый край"]);
                self.label("Смещение X, пиксели", 28, 273, 310, 28);
                self.x_edit = self.control(
                    "EDIT",
                    &placement::display_x(s.layout.x).to_string(),
                    7100,
                    350,
                    268,
                    398,
                    30,
                    WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
                );
                self.button("На 10 px влево", 210, 28, 316, 266);
                self.button("На 10 px вправо", 211, 316, 316, 266);
                self.button("Сбросить положение", 218, 604, 316, 286);
                self.check("Режим перетаскивания мышью", 395, Drag);
                self.label("Для перемещения виджета зажмите Alt и перетащите его мышью.",28,453,840,68);
                self.section("ИГРЫ И ПОЛНЫЙ ЭКРАН", 548);
                self.check("Показывать виджет поверх полноэкранных игр", 579, GameOverlay);
                self.label("В игре удерживайте Ctrl + Alt и перетащите виджет левой кнопкой мыши. Позиция сохраняется на этом экране.",28,617,840,62);
                self.button("Сбросить позицию в игре",GAME_RESET,28,680,405);
            }
            8 => {
                self.section("ИНТЕРФЕЙС И ЗАПУСК", 92);
                let themes: Vec<_> = appearance::UI_THEMES.iter().map(|&(_, name)| name).collect();
                self.combo("Тема настроек", 128, UiTheme, &themes);
                self.combo("Язык приложения", 174, Language, crate::loc::LANGUAGES);
                self.check("Запускать с Windows", 220, Autostart);
                self.label("Тема меняется сразу при наведении.",28,260,840,35);
                self.section("ПРОИЗВОДИТЕЛЬНОСТЬ", 296);
                self.combo(
                    "Частота анимаций",
                    330,
                    Fps,
                    &[
                        "Авто · по монитору",
                        "60 FPS",
                        "144 FPS",
                        "240 FPS",
                        "360 FPS",
                    ],
                );
                self.section("ВОССТАНОВЛЕНИЕ", 426);
                self.button("Вернуть стандартные настройки", 21, 28, 497, 420);
                self.button("Проверить обновления", CHECK_UPDATE, 470, 497, 420);
                self.button(updates::history::TITLE,updates::history::ID,470,533,420);

                self.note("Сброс вступит в силу после применения. Автозапуск сохранится.",580);
            }
            _=>debug_assert!(false,"Unknown settings page {}",page),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_rail_groups_cover_all_controls_without_reassigning_saved_values() {
        use Field::*;
        assert_eq!(GROUPS.len(),9);
        let mut pages=GROUPS.iter().flat_map(|(_,m)|m.iter().map(|(id,_)|*id)).collect::<Vec<_>>();
        pages.sort_unstable();assert_eq!(pages,(0..PAGES as u32).filter(|&p|connections::page(p)==p).collect::<Vec<_>>());
        assert!(100+PAGES as i32<=GROUP_START);
        let hwnd=create_panel(HWND::default()).unwrap();
        let routes:&[(u32,&[Field])]=&[
            (0,&[Text,Eq,AutoWidth,LaneFraction,ManualWidth]),
            (WORDS,&[LyricTiming,Priority,Tolerance,LocalOnly]),
            (2,&[Font,Weight,Color,TextGradient,MarqSpeed]),
            (3,&[Fx(0,0),Fx(0,1),Fx(0,2),Fx(1,0),Fx(1,1),Fx(1,2),FxLoop]),
            (4,&[StripTheme,Gradient,Ambient,BgSpeed,Density,BgSize,Brightness,BgColor,Holiday]),
            (5,&[Shape,Mirror,Ring,CoverFx,CoverSpeed,Orbits]),
            (TRANSITIONS,&[Appear,Change,Duration,MotionBlur,Pause,PauseDuration,Idle,IdleDuration]),
            (MONITORS,&[Anchor,Drag,GameOverlay]),(8,&[UiTheme,Language,Autostart,Fps]),
            (TRANSLATION,&[TranslateMode,TranslateTarget,Dual]),
            (CARD,&[Hover,Click,Progress,Buttons,CardOption(3),CardOption(1),CardOption(2)]),
            (KARAOKE,&[SingleWord,Expression,LyricStyle,InkMode,InkStrength,Upcoming,EntranceHint,LineMotion,StrictMotion,TextGlow,TextGlowMode,TextGlowIntensity]),
            (MODELS_PAGE,&[TranslationPack,TranslateOnline]),(SOURCE_PAGE,&[Service,QueueMode,NextLabel,Obs]),
        ];
        PANEL.with(|s|{let s=s.borrow();let p=s.as_ref().unwrap();
            let mut fields=routes.iter().flat_map(|(page,fields)|fields.iter().map(move|&f|(*page,f))).collect::<Vec<_>>();
            fields.extend(lyrics::translate::IDS.iter().map(|&id|(TRANSLATION,TranslateSource(id as usize))));
            assert_eq!(fields.len(),p.bindings.len(),"removed or unclassified setting");
            for (page,f) in fields {
                let hits=p.bindings.iter().filter(|b|b.field==f).collect::<Vec<_>>();
                assert_eq!(hits.len(),1,"{f:?}");assert_eq!(hits[0].page,page as usize,"{f:?}");
            }
            for (id,page) in [(BROWSER_SETUP,SOURCE_PAGE),(DOMAINS,SOURCE_PAGE),(OBS_COPY,SOURCE_PAGE),
                (full_download::BUTTON,MODELS_PAGE),(model_storage::REMOVE,MODELS_PAGE),(model_storage::DETAILS,MODELS_PAGE),(pack_contents::NOTE,MODELS_PAGE),(TEXT_SLIDER,2),(CHECK_UPDATE,8),(updates::history::ID,8),
                (GAME_RESET,MONITORS),(FIND_VERSIONS,WORDS),(REPLAY_TIMING,TIMING),(VERSIONS,WORDS),(IMPORT_FONT,2),
                (COLOR_LINE,KARAOKE),(COLOR_WORD,KARAOKE),(COLOR_GLOW,KARAOKE)] {
                assert_eq!(p.bounds.iter().filter(|b|b.id==id).map(|b|b.page).collect::<Vec<_>>(),[Some(page as usize)],"control {id}");
            }
        });
        unsafe{DestroyWindow(hwnd).unwrap();}
    }

    #[test]
    fn karaoke_is_one_rail_stop_after_translation_not_a_lyrics_tab(){
        let g=page_group(KARAOKE);let lyrics=page_group(WORDS);let tr=page_group(TRANSLATION);
        assert_eq!(KARAOKE,13);assert_eq!(GROUP_START+g as i32,127);
        assert_eq!(GROUPS[g].1,&[(KARAOKE,"Караоке")][..]);
        assert_eq!(GROUPS[lyrics].1,&[(WORDS,"Поиск текста"),(TIMING,"Синхронизация")][..]);
        assert_eq!((page_group(SOURCE_PAGE),page_group(MONITORS),page_group(8)),(4,5,6));
        let index=RAIL_ORDER.iter().position(|&i|i==tr).unwrap();
        assert_eq!(RAIL_ORDER[index+1],g);
        let mut ids=RAIL_ORDER.to_vec();ids.sort_unstable();assert_eq!(ids,(0..GROUPS.len()).collect::<Vec<_>>());
        for scale in [0.55f32,0.61,0.75,1.,1.25,1.5,1.75,2.]{
            let px=|n:i32|(n as f32*scale).round() as i32;
            for pair in RAIL_ORDER.windows(2){assert!(px(GROUP_Y[pair[0]])+px(41)<px(GROUP_Y[pair[1]]));}
            assert!(px(GROUP_Y[g])+px(41)<px(478),"overlaps Settings heading");
        }
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe{
            let get=|id|GetDlgItem(Some(hwnd),id).unwrap();
            let click=|id|{send(get(id),BM_CLICK,WPARAM(0),LPARAM(0));};
            let shown=|h|GetWindowLongW(h,GWL_STYLE) as u32 & WS_VISIBLE.0!=0;
            let page=||PANEL.with(|s|s.borrow().as_ref().unwrap().page);
            let one=PANEL.with(|s|s.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::SingleWord).unwrap().hwnd);
            assert!(GetDlgItem(Some(hwnd),100+KARAOKE as i32).is_err(),"duplicate top Karaoke tab");
            click(GROUP_START+tr as i32);click(GROUP_START+g as i32);assert_eq!(page(),KARAOKE);assert!(shown(one));
            assert_eq!(window_text(get(GROUP_START+g as i32)),loc::tr("Караоке"));
            click(GROUP_START+lyrics as i32);
            assert!(shown(get(100+WORDS as i32))&&shown(get(100+TIMING as i32))&&!shown(one));
            click(100+TIMING as i32);
            for query in ["караоке","karaoke"]{
                click(SEARCH);SetWindowTextW(get(7310),&HSTRING::from(query)).unwrap();click(7311);
                assert_eq!(page(),KARAOKE);assert!(shown(one));click(NAV_BACK);assert_eq!(page(),TIMING);
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn connections_overview_preserves_sources_queue_and_endpoint_states(){
        let hwnd=create_panel(HWND::default()).unwrap();
        let click=|id|unsafe{send(GetDlgItem(Some(hwnd),id).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));};
        let shown=|id|unsafe{GetWindowLongW(GetDlgItem(Some(hwnd),id).unwrap(),GWL_STYLE) as u32 & WS_VISIBLE.0 !=0};
        let service=PANEL.with(|s|{let s=s.borrow();let p=s.as_ref().unwrap();
            let b=p.bindings.iter().find(|b|b.field==Field::Service).unwrap();
            let options=["Последний активный","Spotify","Яндекс Музыка","Apple Music","YouTube Music","SoundCloud","VK","Браузер"];
            assert_eq!(b.items,options.len());for(i,v)in options.iter().enumerate(){assert_eq!(b.item_text(i),loc::tr(v));}
            unsafe{GetDlgCtrlID(b.hwnd)}
        });
        click(GROUP_START+page_group(SOURCE_PAGE) as i32);
        assert!(shown(service)&&shown(BROWSER_SETUP)&&shown(DOMAINS)&&shown(OBS_COPY));
        let copy=unsafe{GetDlgItem(Some(hwnd),OBS_COPY).unwrap()};
        let enabled=|h|unsafe{windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool()};
        let (queue,obs)=PANEL.with(|v|{let v=v.borrow();let p=v.as_ref().unwrap();
            let q=p.bindings.iter().find(|b|b.field==Field::QueueMode).unwrap();
            for(i,t)in ["Выключен","Читать только открытую панель","Разрешить открывать очередь"].iter().enumerate(){assert_eq!(q.item_text(i),loc::tr(t));}
            assert_eq!(q.items,3);(q.hwnd,p.bindings.iter().find(|b|b.field==Field::Obs).unwrap().hwnd)
        });
        assert!(!enabled(copy));unsafe{send(obs,BM_CLICK,WPARAM(0),LPARAM(0));}
        assert!(!enabled(copy),"draft-only OBS must not expose a live link");
        for old in [9,BROWSER_PAGE,OBS_PAGE]{transition::switch(old);assert_eq!(PANEL.with(|v|v.borrow().as_ref().unwrap().page),SOURCE_PAGE);}
        assert!(shown(unsafe{GetDlgCtrlID(queue)}));
        assert_eq!(Field::QueueMode.kind(),8);assert_eq!(Field::NextLabel.kind(),8);
        assert!(!shown(connections::BODY));click(connections::HELP);assert!(shown(connections::BODY));
        assert!(window_text(unsafe{GetDlgItem(Some(hwnd),connections::BODY).unwrap()}).contains(loc::tr("WaveBar закрывает только очередь, которую сам открыл. При взаимодействии с компьютером во время чтения очередь остаётся открытой.")));
        click(connections::HELP);assert!(!shown(connections::BODY));
        click(GROUP_START+page_group(8) as i32);assert!(!shown(service)&&!shown(OBS_COPY)&&shown(CHECK_UPDATE));
        unsafe{DestroyWindow(hwnd).unwrap();}
    }

    #[test]
    fn native_text_glow_is_independent_and_preserves_a_custom_color_across_modes(){
        use Field::*;
        let initial=Settings::default();
        assert_eq!((initial.text_glow,initial.text_glow_mode,initial.text_glow_rgb,initial.text_glow_intensity),(false,0,0xffffff,1));
        let mut app=App::new();app.set=initial;
        app.set.expression=0;app.set.ambient=0;app.set.gradient=false;app.set.text_rgb=0xE2B095;
        let original=app.set;APPS.with(|v|v.borrow_mut().push(app));
        let hwnd=create_panel(HWND::default()).unwrap();transition::switch(KARAOKE);refresh();
        unsafe{
            let get=|f:Field|PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==f).unwrap().hwnd);
            let enabled=|h|windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool();
            let shown=|h|GetWindowLongW(h,GWL_STYLE) as u32 & WS_VISIBLE.0!=0;
            let click=|h|{send(h,BM_CLICK,WPARAM(0),LPARAM(0));};
            let choose=|f,n|{let h=get(f);send(h,CB_SETCURSEL,WPARAM(n),LPARAM(0));
                send(hwnd,WM_COMMAND,WPARAM(GetDlgCtrlID(h)as usize|((CBN_SELENDOK as usize)<<16)),LPARAM(h.0 as isize));};
            let color=GetDlgItem(Some(hwnd),COLOR_GLOW).unwrap();
            assert!(enabled(get(TextGlow))&&!enabled(get(TextGlowMode))&&!enabled(get(TextGlowIntensity))&&!shown(color));
            click(get(TextGlow));
            assert!(enabled(get(TextGlowMode))&&enabled(get(TextGlowIntensity))&&!shown(color));
            choose(TextGlowMode,2);assert!(shown(color)&&enabled(color));
            // Same staging path as the native picker after its OK; no modal or system setting.
            stage(TextGlowRgb,0x345EAC);refresh();assert!(window_text(color).contains("#345EAC"));
            choose(TextGlowIntensity,2);choose(TextGlowMode,1);assert!(!shown(color));choose(TextGlowMode,2);
            let draft=draft_values().0;assert!(shown(color)&&draft.text_glow);
            assert_eq!((draft.text_glow_mode,draft.text_glow_rgb,draft.text_glow_intensity),(2,0x345EAC,2));
            assert_eq!((draft.gradient,draft.ambient,draft.expression,draft.text_rgb,draft.line_rgb,draft.word_rgb),
                (original.gradient,original.ambient,original.expression,original.text_rgb,original.line_rgb,original.word_rgb));
            assert_eq!(values().0,original);
            click(GetDlgItem(Some(hwnd),CANCEL_ALL).unwrap());assert_eq!(draft_values().0,original);
            assert!(!shown(color)&&!enabled(get(TextGlowIntensity)));DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn karaoke_glow_rows_fit_the_existing_column_and_footer_at_all_scales(){
        use Field::*;
        let hwnd=create_panel(HWND::default()).unwrap();
        PANEL.with(|state|{let state=state.borrow();let p=state.as_ref().unwrap();
            let bound=|f|{let h=p.bindings.iter().find(|b|b.field==f).unwrap().hwnd;p.bounds.iter().find(|b|b.hwnd==h).unwrap()};
            let custom=p.bounds.iter().find(|b|b.id==COLOR_GLOW).unwrap();
            let levels=[bound(StrictMotion),bound(TextGlow),bound(TextGlowMode),bound(TextGlowIntensity),custom];
            for scale in [0.61f32,0.75,1.,1.25,1.5,2.]{
                let px=|n:i32|(n as f32*scale).round() as i32;
                for pair in levels.windows(2){
                    let r=pair[0];let h=if r.combo_height>0{r.combo_height}else{r.h};
                    assert!(px(r.y)+px(h)<px(pair[1].y));
                }
                assert!(levels.iter().all(|r|r.page==Some(KARAOKE as usize)&&r.x>=SIDE+RIGHT));
                assert!(px(custom.y)+px(custom.h)<px(FOOTER_Y));
            }
        });
        unsafe{DestroyWindow(hwnd).unwrap();}
    }

    #[test]
    fn widget_and_card_have_fixed_rail_rects_and_no_header(){
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe{
            let get=|id|GetDlgItem(Some(hwnd),id).unwrap();
            let click=|id|{send(get(id),BM_CLICK,WPARAM(0),LPARAM(0));};
            let pos=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();[r.left,r.top,r.right,r.bottom]};
            let shown=|h|GetWindowLongW(h,GWL_STYLE) as u32 & WS_VISIBLE.0!=0;
            let ids=[GROUP_START,GROUP_START+8,GROUP_START+1];let h=ids.map(get);
            for (w,he)in[(1504,926),(1150,720),(1742,1026),(940,610)]{
                SetWindowPos(hwnd,None,0,0,w,he,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                send(hwnd,WM_LAYOUT,WPARAM(0),LPARAM(0));click(ids[0]);
                let before=h.map(pos);assert!(h.iter().copied().all(shown));
                assert!(before[0][3]<before[1][1]&&before[1][3]<before[2][1]);
                assert!(before.iter().all(|r|r[0]==before[0][0]&&r[2]==before[0][2]));
                let preview=PANEL.with(|p|p.borrow().as_ref().unwrap().preview);let small=pos(preview);
                click(ids[1]);click(ids[1]);assert_eq!(h.map(pos),before);
                assert!(pos(preview)[3]-pos(preview)[1]>small[3]-small[1]);
                PANEL.with(|s|{let b=s.borrow();let p=b.as_ref().unwrap();assert_eq!(p.page,CARD);
                    for id in ids{assert_eq!(p.bounds.iter().filter(|b|b.id==id).count(),1);}
                    assert!(p.bounds.iter().all(|b|b.id!=100&&b.id!=100+CARD as i32));
                });
                click(SEARCH);assert!(h.iter().copied().all(shown));finder::close(hwnd);assert!(h.iter().copied().all(shown));
                click(ids[0]);assert_eq!(h.map(pos),before);
                assert!(GetDlgItem(Some(hwnd),100).is_err()&&GetDlgItem(Some(hwnd),100+CARD as i32).is_err());
            }
            click(GROUP_START+page_group(WORDS) as i32);assert!(h.iter().copied().all(shown));
            assert!(shown(get(100+WORDS as i32)));DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn card_rail_order_preserves_existing_ids_and_other_group_positions(){
        assert_eq!(page_group(0),0);assert_eq!(CARD,12);assert_eq!(page_group(CARD),8);assert_eq!(page_group(2),1);
        assert_eq!(RAIL_ORDER,[0,8,1,2,3,7,4,5,6]);
        assert_eq!(GROUP_Y,[155,247,333,379,510,556,602,425,201]);
        for scale in [0.61_f32,0.75,0.85,1.,1.25,1.5,2.]{let px=|n:i32|(n as f32*scale).round()as i32;
            assert!(px(GROUP_Y[0])+px(41)<px(GROUP_Y[8]));
            assert!(px(GROUP_Y[8])+px(41)<px(GROUP_Y[1]));
            assert!(px(GROUP_Y[1])+px(41)<px(300));
        }
        for lang in [1,2,3,4,5,6,8,9]{let card=loc::local(lang,"Карточка");assert!(!card.is_empty());if lang!=2{assert_ne!(card,"Карточка");}}
    }

}
