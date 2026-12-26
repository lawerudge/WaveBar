//! Aliases explicitly supplied in recording metadata, not guessed romanization.
//! No API or new data source. Never erase a performance/version qualifier.
pub(super) fn east(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x31f0..=0x31ff | 0x3400..=0x9fff |
        0x20000..=0x2fa1f | 0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af)
}

pub(super) fn qualifier(s: &str) -> bool {
    let n=crate::matching::norm(s);
    n.split_whitespace().any(|w| matches!(w,"live"|"remix"|"mix"|"edit"|"instrumental"|"inst"|
        "karaoke"|"acoustic"|"version"|"ver"|"remaster"|"remastered"|"concert"|"tv"|"cover"|
        "demo"|"sped"|"slowed"|"feat"|"ft"|"translation"|"translated"|"ost"|"offvocal")) ||
        ["ライヴ","ライブ","リミックス","リマスター","カバー","カヴァー","インスト","バージョン","ヴァージョン","アコースティック",
         "日本語版","英語版","中文版","韩语版","韓語版","版","伴奏","现场","現場","翻唱","翻译","翻訳","翻譯","번역",
         "라이브","리믹스","버전","커버","반주","콘서트","연주","공연"].iter().any(|v|n.contains(*v))
}

pub(super) fn pair(s:&str)->Option<(&str,&str)> {
    if s.len()>512 || s.chars().any(char::is_control) {return None;}
    let s=s.trim();
    let (a,b)=s.strip_suffix(')').and_then(|v|v.rsplit_once('('))
        .or_else(||s.strip_suffix('）').and_then(|v|v.rsplit_once('（')))
        .or_else(||s.split_once(" / "))?;
    let (a,b)=(a.trim(),b.trim());
    if [a,b].iter().any(|v| v.chars().count()<2 || v.contains(['(',')','（','）','[',']','/']) || qualifier(v)) {return None;}
    let has_east=|s:&str|s.chars().any(east);
    if !has_east(a) && !has_east(b) {return None;}
    Some((a,b))
}

pub(super) fn equivalent(a:&str,b:&str,exact:fn(&str,&str)->bool)->bool {
    if exact(a,b) {return true;}
    match (pair(a),pair(b)) {
        (Some((a1,a2)),None) => exact(a1,b) || (a1.chars().any(east)!=a2.chars().any(east) && exact(a2,b)),
        (None,Some((_b1,_b2))) => equivalent(b,a,exact),
        (Some((a1,a2)),Some((b1,b2))) => (exact(a1,b1) && exact(a2,b2)) || (exact(a1,b2) && exact(a2,b1)),
        _=>false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_observed_script_aliases_not_performance_qualifiers() {
        let eq=|a,b|equivalent(a,b,super::super::lyricsfile::same_title);
        assert!(eq("薄明の道（Test Road）","Test Road"));
        assert!(eq("Test Road (薄明の道)","薄明の道"));
        assert!(eq("가상의 별 / Quiet Star","Quiet Star"));
        assert!(eq("Test Road (薄明の道)","薄明の道（Test Road）"));
        assert!(!eq("架空道（Test Road）","別の道（Test Road）"));
        for bad in ["薄明の道（Japanese Ver.）","薄明の道 (ライブ)","薄明の道（现场版）","薄明の道 / 라이브","薄明の道 (TV size)"] {
            assert!(!eq(bad,"薄明の道"),"{bad}");
        }
    }
}
