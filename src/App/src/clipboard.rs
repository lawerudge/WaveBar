//! Copy track metadata to the Windows Unicode clipboard.
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

struct GlobalBlock(Option<HGLOBAL>);
impl Drop for GlobalBlock {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() { unsafe { let _ = GlobalFree(Some(handle)); } }
    }
}

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } }
}

fn clipboard_utf16(text: &str) -> Vec<u16> {
    // Embedded NULs cannot be represented by CF_UNICODETEXT. Do not truncate the track name.
    text.replace('\0', "").encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copies text without reading the clipboard. Windows owns the movable block after success.
pub fn copy_text(owner: HWND, text: &str) -> Result<(), String> {
    if owner.0.is_null() { return Err("Не найдено окно для копирования.".into()); }
    let wide = clipboard_utf16(text);
    let bytes = wide.len().checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| "Название слишком длинное для копирования.".to_string())?;
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes)
            .map_err(|error| format!("Не удалось подготовить текст: {error}"))?;
        let mut block = GlobalBlock(Some(handle));
        let destination = GlobalLock(handle) as *mut u16;
        if destination.is_null() { return Err("Не удалось выделить память для копирования.".into()); }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), destination, wide.len());
        // A zero return can mean the final lock was successfully released; do not treat it as failure.
        let _ = GlobalUnlock(handle);

        let mut opened = false;
        for attempt in 0..5 {
            if OpenClipboard(Some(owner)).is_ok() { opened = true; break; }
            if attempt < 4 { std::thread::sleep(std::time::Duration::from_millis(8)); }
        }
        if !opened { return Err("Буфер обмена занят. Попробуйте скопировать ещё раз.".into()); }
        let _clipboard = Clipboard;
        EmptyClipboard().map_err(|error| format!("Не удалось открыть буфер для записи: {error}"))?;
        SetClipboardData(CF_UNICODETEXT, Some(HANDLE(handle.0)))
            .map_err(|error| format!("Не удалось скопировать название: {error}"))?;
        block.0 = None; // Ownership transferred to Windows; never GlobalFree this successful block.
    }
    Ok(())
}


pub fn track_text(title: &str, artist: &str) -> String {
    let title = title.replace('\0', "");
    let artist = artist.replace('\0', "");
    match (title.trim(), artist.trim()) {
        (title, "") => title.to_owned(),
        ("", artist) => artist.to_owned(),
        (title, artist) => format!("{title} — {artist}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_the_metadata_in_title_artist_order_without_missing_field_separators() {
        assert_eq!(track_text(" Песня 🎵 ", " Исполнитель "), "Песня 🎵 — Исполнитель");
        assert_eq!(track_text("Трек", ""), "Трек");
        assert_eq!(track_text("", "Автор"), "Автор");
        assert!(track_text(" ", "").is_empty());
        assert_eq!(track_text("Но\0чь", "М83"), "Ночь — М83");
    }
    #[test]
    fn clipboard_payload_keeps_unicode_and_has_one_final_terminator() {
        let wide = clipboard_utf16("Песня 🎵\0 — 作者");
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.iter().filter(|&&unit| unit == 0).count(), 1);
        assert_eq!(String::from_utf16(&wide[..wide.len()-1]).unwrap(), "Песня 🎵 — 作者");
    }
}
