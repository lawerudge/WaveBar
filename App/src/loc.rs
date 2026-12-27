//! Localization is confined to the display boundary. Saved IDs, track names
//! and provider-specific strings used for matching never change with the UI.
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, OnceLock},
};

// Persisted IDs retain the gaps left by removed languages.
pub const IDS: &[u32] = &[0,1,2,3,4,5,6,8,9];
pub const LANGUAGES: &[&str] = &[
    "Как в Windows",
    "English",
    "Русский",
    "Polski",
    "Українська",
    "Deutsch",
    "简体中文（普通话）",
    "Español",
    "Français",
];
pub fn resolve(id: u32) -> u32 {
    if id != 0 && IDS.contains(&id) {
        return id;
    }
    static SYSTEM: OnceLock<u32> = OnceLock::new();
    *SYSTEM.get_or_init(|| {
        match unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff {
            0x19 => 2,
            0x15 => 3,
            0x22 => 4,
            0x07 => 5,
            0x04 => 6,
            0x0a => 8,
            0x0c => 9,
            _ => 1,
        }
    })
}
pub fn current() -> u32 {
    resolve(crate::LANG.load(Ordering::Relaxed))
}
pub fn rtl() -> bool {
    current() == 10
}
type Table = HashMap<&'static str, [&'static str; 10]>;
fn table() -> &'static Table {
    static DATA: OnceLock<Table> = OnceLock::new();
    DATA.get_or_init(|| {
        include_str!("translations.psv")
            .lines().chain(include_str!("model_storage_i18n.psv").lines())
            .filter_map(|line| {
                let row: [&str; 10] = line.split('|').collect::<Vec<_>>().try_into().ok()?;
                Some((row[0], row))
            })
            .collect()
    })
}
pub fn local(id: u32, key: &str) -> &str {
    let col = match resolve(id) {
        2 => return key,
        1 => 1,
        n => n - 1,
    };
    // Existing saved UI IDs are sparse. This supplemental catalog only includes
    // supported locales: RU, EN, PL, UK, DE, zh-Hans, ES and FR.
    static EXTRA: OnceLock<HashMap<&'static str, [&'static str; 8]>> = OnceLock::new();
    if let Some(row) = EXTRA.get_or_init(|| include_str!("settings_a_ru_en.psv")
        .lines().map(|line| {
            let r: [&str; 8] = line.split('|').collect::<Vec<_>>().try_into()
                .expect("validated settings catalog row");
            (r[0], r)
        }).collect()).get(key) {
        return row[if col >= 7 { col as usize - 1 } else { col as usize }];
    }
    table().get(key).map(|r| r[col as usize]).unwrap_or(key)
}
pub fn tr(key: &str) -> &str {
    local(current(), key)
}
pub fn title() -> String {
    // The Windows taskbar thumbnail inherits this HWND title. Keep it short
    // and stable across languages; section names remain translated inside the app.
    crate::DISPLAY_RELEASE_NAME.to_owned()
}
pub fn source(s: &str) -> String {
    s.split(" · ")
        .map(|part| {
            if let Some(p) = part.strip_prefix("приоритет ") {
                format!("{} {p}", tr("приоритет"))
            } else {
                tr(part).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
pub fn samples(id: u32) -> (&'static str, &'static str) {
    let id = resolve(id);
    (
        local(id, "Ночной город"),
        if matches!(id, 1 | 3 | 5 | 8 | 9) {
            "星光与旋律"
        } else {
            "Midnight City"
        },
    )
}
fn demo_line(start: usize, s: &str) -> String {
    let w = s
        .split_whitespace()
        .enumerate()
        .map(|(i, word)| format!("<00:0{}>{word}", start + i))
        .collect::<Vec<_>>()
        .join(" ");
    format!("[00:0{start}]{w}")
}

pub fn demo() -> String {
    format!(
        "[Verse]\n{}\n[Chorus]\n{}\n[00:06]",
        demo_line(0, tr("Ночь зажигает огни")),
        demo_line(3, tr("Громче звучит город!"))
    )
}

pub fn entrance_demo() -> String {
    format!("[Verse]\n{}\n[00:02.40]\n[Chorus]\n{}\n[00:10]",
        demo_line(0, tr("Ночь зажигает огни")),
        demo_line(7, tr("Громче звучит город!")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translations_are_complete_and_samples_use_two_scripts() {
        let src = include_str!("translations.psv");
        assert_eq!(table().len(), src.lines().count()+include_str!("model_storage_i18n.psv").lines().count());
        for key in [
            "Текста нет",
            "Предпросмотр",
            "Праздничная тема",
            "Очередь Spotify",
            "Программа",
            "Применить всё",
            "Язык приложения",
            "Выйти из WaveBar?",
            "Шрифт и текст",
            "Выкл.",
            "включено",
            "Далее",
        ] {
            assert!(
                table().contains_key(key) || table().contains_key(key.to_uppercase().as_str()),
                "{key}"
            );
        }
        for v in table().values() {
            assert!(v.iter().all(|text| !text.trim().is_empty()));
            for &id in &IDS[1..] {
                assert_eq!(
                    local(id, v[0]),
                    v[match id {
                        2 => 0,
                        1 => 1,
                        n => n as usize - 1,
                    }]
                );
            }
        }
        for &id in &IDS[1..] {
            let (a, b) = samples(id);
            assert!(!a.is_empty() && !b.is_empty());
            assert_eq!(b.is_ascii(), matches!(id, 2 | 4 | 6 | 7 | 10));
        }
        assert_eq!(local(1,"Rubik · встроенный"),"Rubik · built-in");
        assert_eq!(local(3, "Слова"), "Tekst piosenki");
        assert_eq!(local(6, "Шрифт"), "字体");
        assert_eq!(IDS.len(), LANGUAGES.len());
        assert_eq!(resolve(10),resolve(0));
        assert_eq!(resolve(7),resolve(0));
    }
}

#[test]
fn model_storage_catalog_is_complete_and_localized() {
    fn tokens(s:&str)->Vec<&str>{
        let mut v:Vec<_>=s.split('{').skip(1).map(|p|p.split_once('}').unwrap().0).collect();
        v.sort_unstable();v
    }
    let mut keys=std::collections::HashSet::new();
    for line in include_str!("model_storage_i18n.psv").lines(){
        let row:Vec<_>=line.split('|').collect();
        assert_eq!(row.len(),10);assert!(keys.insert(row[0]));
        for (id,col) in [(2,0),(1,1),(3,2),(4,3),(5,4),(6,5),(8,7),(9,8)] {
            assert_eq!(local(id,row[0]),row[col]);
            assert!(!row[col].trim().is_empty());
            assert_eq!(tokens(row[col]),tokens(row[0]));
        }
    }
    assert_eq!(keys.len(),21);
}

#[test]
fn settings_catalog_covers_every_supported_locale_and_keeps_tokens() {
    fn tokens(s: &str) -> Vec<&str> {
        let mut v: Vec<_> = s.split('{').skip(1).map(|p| p.split_once('}').unwrap().0).collect();
        v.sort_unstable(); v
    }
    let mut keys = std::collections::HashSet::new();
    for line in include_str!("settings_a_ru_en.psv").lines() {
        let row: Vec<_> = line.split('|').collect();
        assert_eq!(row.len(),8);
        assert!(keys.insert(row[0]));
        for (&id, text) in [2,1,3,4,5,6,8,9].iter().zip(&row) {
            assert_eq!(local(id,row[0]),*text);
            assert!(!text.trim().is_empty());
            assert_eq!(tokens(text),tokens(row[0]),"{}: {}",id,row[0]);
        }
    }
    assert_eq!(local(1,"Русский · затем оригинал"),"Russian · then original");
    assert_eq!(local(6,"На панели"),"任务栏");
    assert_eq!(local(9,"Подключения"),"Connexions");
}

#[test]
fn profile_removal_dialog_uses_a_translation_for_each_supported_ui_language(){
    let keys=["Создать","Удалить","Вернуть","Скрыть этот профиль из списка?","Удалить сохранённый профиль?",
        "Текущий вид и несохранённые изменения останутся.",
        "Файл останется в папке приложения. Чтобы снова показать скрытые профили, нажмите «Вернуть» рядом со списком.",
        "Показать скрытые профили из этой папки","Не удалось изменить список профилей. Проверьте, не изменился ли сам профиль."];
    for key in keys {
        let row=table().get(key).expect("profile confirmation belongs in the multilingual table");
        assert!(row.iter().all(|text|!text.trim().is_empty()));
        for &lang in &IDS[1..] {
            if lang==2 {assert_eq!(local(lang,key),key);} else {assert_ne!(local(lang,key),key,"{key} in language {lang}");}
        }
    }
    for &lang in &IDS[1..] {
        assert!(local(lang,keys[6]).contains(local(lang,keys[2])) && !local(lang,keys[6]).contains(local(lang,"Действия")),"Use the actual Restore button label in language {lang}");
    }
}

#[test]
fn dynamic_fx_and_source_display_labels_are_localized() {
    let labels = [
        ("Доп. строка", ["Доп. строка","Additional line","Dodatkowy wiersz","Додатковий рядок","Zusatzzeile","附加行","Línea adicional","Ligne supplémentaire"]),
        ("Яндекс Музыка", ["Яндекс Музыка","Yandex Music","Yandex Music","Яндекс Музика","Yandex Music","Yandex Music","Yandex Music","Yandex Music"]),
    ];
    for (key, expected) in labels {
        for (id, value) in [2,1,3,4,5,6,8,9].into_iter().zip(expected) {
            assert_eq!(local(id,key),value,"{key} in language {id}");
        }
    }
}
