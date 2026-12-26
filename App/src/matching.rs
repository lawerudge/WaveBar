//! Loose track matching for lyric providers whose catalogues spell titles and artists differently
//! (Yandex Music adds "feat." and "Remastered", NetEase transliterates, LRCLIB is user-edited).
//! Pure functions: no Windows APIs, so they are unit-tested anywhere.

/// Lower-case, `ё` → `е`, everything that is not a letter or digit becomes a single space.
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = true;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = if c == 'ё' { 'е' } else { c };
        if c.is_alphanumeric() {
            out.push(c);
            space = false;
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    out.trim_end().to_string()
}

/// Rough Russian -> Latin transliteration, so "Макс Корж" can meet "Max Korzh".
pub fn translit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in norm(s).chars() {
        let t = match c {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' => "g", 'д' => "d", 'е' => "e", 'ж' => "zh", 'з' => "z",
            'и' => "i", 'й' => "y", 'к' => "k", 'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p",
            'р' => "r", 'с' => "s", 'т' => "t", 'у' => "u", 'ф' => "f", 'х' => "h", 'ц' => "ts", 'ч' => "ch",
            'ш' => "sh", 'щ' => "sh", 'ъ' => "", 'ы' => "y", 'ь' => "", 'э' => "e", 'ю' => "yu", 'я' => "ya",
            'ё' => "e", 'і' => "i", 'ї' => "i", 'є' => "e",
            _ => { out.push(c); continue; }
        };
        out.push_str(t);
    }
    // collapse the usual spelling variants so zh/j, kh/h, ck/k, y/i compare equal
    out.replace("kh", "h").replace("ck", "k").replace("x", "ks").replace("j", "zh").replace("y", "i").replace("w", "v")
}

/// Edit-distance similarity, 0.0..=1.0.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    1.0 - prev[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// "Song (feat. X) - Remastered 2011" -> "Song".
pub fn clean_title(title: &str) -> String {
    let mut end = title.len();
    let lower = title.to_ascii_lowercase();
    for marker in [" (", " [", " - ", " – ", " — ", " feat.", " feat ", " ft.", " ft "] {
        // ASCII lower-casing keeps byte offsets identical to the original string.
        if let Some(i) = lower.find(marker) {
            end = end.min(i);
        }
    }
    let cut = title[..end].trim();
    if cut.is_empty() { title.trim().to_string() } else { cut.to_string() }
}

/// "A, B & C feat. D" -> "A".
pub fn first_artist(artist: &str) -> String {
    let mut end = artist.len();
    for marker in [", ", ";", " & ", " feat.", " feat ", " ft.", " ft ", " и ", " x ", " × "] {
        if let Some(i) = artist.find(marker) {
            end = end.min(i);
        }
    }
    let cut = artist[..end].trim();
    if cut.is_empty() { artist.trim().to_string() } else { cut.to_string() }
}

pub fn title_ok(a: &str, b: &str) -> bool {
    let (x, y) = (norm(&clean_title(a)), norm(&clean_title(b)));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x == y {
        return true;
    }
    let (short, long) = if x.len() <= y.len() { (&x, &y) } else { (&y, &x) };
    if short.chars().count() >= 4 && long.contains(short.as_str()) && short.len() * 10 >= long.len() * 6 {
        return true;
    }
    let (tx, ty) = (translit(&x), translit(&y));
    tx == ty || similarity(&tx, &ty) >= 0.84
}

/// Same title after cleaning decorations and spelling variants (stricter than `title_ok`).
pub fn title_exact(a: &str, b: &str) -> bool {
    let (x, y) = (norm(&clean_title(a)), norm(&clean_title(b)));
    !x.is_empty() && (x == y || translit(&x) == translit(&y))
}

/// True when the artist strings share a whole name or at least one word of 3+ letters.
pub fn artist_ok(a: &str, b: &str) -> bool {
    let (x, y) = (norm(a), norm(b));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x == y || x.contains(&y) || y.contains(&x) {
        return true;
    }
    if x.split(' ').any(|w| w.chars().count() >= 3 && y.split(' ').any(|v| v == w)) {
        return true;
    }
    let (tx, ty) = (translit(&x), translit(&y));
    tx == ty
        || tx.contains(&ty)
        || ty.contains(&tx)
        || similarity(&tx, &ty) >= 0.75
        || tx.split(' ').any(|w| w.chars().count() >= 4 && ty.split(' ').any(|v| similarity(w, v) >= 0.8))
}

pub fn duration_ok(wanted_s: i64, found_s: f64, tolerance_s: f64) -> bool {
    (found_s - wanted_s as f64).abs() <= tolerance_s
}

/// NetEase and some uploads put credits ("作词 : …", "Lyrics by …") in as timed lines.
pub fn is_credit_line(text: &str) -> bool {
    let t = text.trim();
    const CJK: [&str; 8] = ["作词", "作曲", "编曲", "制作人", "作詞", "編曲", "詞：", "曲："];
    if CJK.iter().any(|p| t.starts_with(p)) {
        return true;
    }
    let low = t.to_lowercase();
    ["lyrics by", "composed by", "written by", "produced by", "arranged by", "слова:", "музыка:", "автор слов", "композитор:"]
        .iter()
        .any(|p| low.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_lose_decorations_but_keep_the_song() {
        assert_eq!(clean_title("Звезда по имени Солнце (feat. Кто-то)"), "Звезда по имени Солнце");
        assert_eq!(clean_title("Song - Remastered 2011"), "Song");
        assert_eq!(clean_title("Plain"), "Plain");
        assert_eq!(clean_title("(Intro)"), "(Intro)");
        assert!(title_ok("Группа крови", "Группа Крови - Remastered"));
        assert!(title_ok("Ёлка", "елка"));
        assert!(!title_ok("Звезда", "Солнце"));
    }

    #[test]
    fn artists_match_across_lists_and_spellings() {
        assert_eq!(first_artist("Кино, Виктор Цой"), "Кино");
        assert_eq!(first_artist("A & B"), "A");
        assert!(artist_ok("Макс Корж", "Макс Корж & Друг"));
        assert!(artist_ok("Виктор Цой", "Цой"));
        assert!(!artist_ok("Кино", "Ляпис Трубецкой"));
        assert!(!artist_ok("", "Кино"));
    }

    #[test]
    fn cyrillic_and_latin_spellings_meet() {
        assert!(artist_ok("Макс Корж", "Max Korzh"));
        assert!(artist_ok("Мумий Тролль", "Mumiy Troll"));
        assert!(artist_ok("Монеточка", "Monetochka"));
        assert!(!artist_ok("Кино", "Mumiy Troll"));
        assert!(title_ok("Малый повзрослел", "Malyi povzroslel"));
        assert!(title_exact("Ёлка (feat. X)", "елка"));
        assert!(!title_ok("Звезда", "Солнце"));
        assert!(similarity("abc", "abd") > 0.6);
    }

    #[test]
    fn duration_window_and_credit_lines() {
        assert!(duration_ok(200, 201.4, 3.0));
        assert!(!duration_ok(200, 210.0, 3.0));
        assert!(is_credit_line("作词 : Someone"));
        assert!(is_credit_line("Слова: Иванов"));
        assert!(!is_credit_line("Я хочу быть с тобой"));
    }
}
