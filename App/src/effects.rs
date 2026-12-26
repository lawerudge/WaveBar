//! Stable effect identifiers: labels can change without reinterpreting saved settings.
pub const AMBIENT: &[(u32, &str)] = &[
    (0,"Выключен"), (5,"Звёздная пыль"), (6,"Метеоры"), (7,"Светлячки"),
    (8,"Снег"), (9,"Северное сияние"), (10,"Пиксельные искры"),
];
pub const APPEAR: &[(u32, &str)] = &[
    (0,"Без анимации"),(1,"Снизу вверх"),(2,"Мягкая пружина"),
    (3,"Проявление"),(4,"Мягкое увеличение"),
];
pub const CHANGE: &[(u32, &str)] = &[
    (0,"Без анимации"),(1,"Направленное размытие"),(2,"Растворение"),
    (3,"Вверх / вниз с размытием"),(4,"Пружинный толчок"),
];
pub const TEXT: &[(u32, &str)] = &[
    (0,"Без эффекта"),(1,"Fade In / Out"),(2,"Slide · сверху"),
    (3,"Slide · снизу"),(4,"Slide · слева"),(5,"Slide · справа"),
    (6,"Typewriter · печать"),(8,"Wave · волна"),
    (9,"Blur In · из размытия"),(11,"Scale In · из масштаба"),
];

pub fn index(catalog: &[(u32, &str)], id: u32) -> usize {
    catalog.iter().position(|entry|entry.0==id).unwrap_or(0)
}
fn sanitize(catalog: &[(u32, &str)], id: u32, fallback:u32) -> u32 {
    if catalog.iter().any(|entry|entry.0==id){id}else{fallback}
}
pub fn sanitize_ambient(id:u32)->u32 {sanitize(AMBIENT,id,0)}
pub fn sanitize_appear(id:u32)->u32 {sanitize(APPEAR,id,3)}
pub fn sanitize_change(id:u32)->u32 {sanitize(CHANGE,id,2)}
pub fn sanitize_text(id:u32)->u32 {sanitize(TEXT,id,1)}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removed_effects_migrate_without_reusing_their_identifiers() {
        for id in [1,2,3,11] {assert_eq!(sanitize_ambient(id),0);}
        for id in [5,6] {assert_eq!(sanitize_appear(id),3);}
        for id in [5,6,7] {assert_eq!(sanitize_change(id),2);}
        for id in [7,10] {assert_eq!(sanitize_text(id),1);}
        for (catalog,sanitizer) in [(AMBIENT,sanitize_ambient as fn(u32)->u32),(APPEAR,sanitize_appear),
            (CHANGE,sanitize_change),(TEXT,sanitize_text)] {
            for (position,(id,_)) in catalog.iter().enumerate(){
                assert_eq!(sanitizer(*id),*id);assert_eq!(index(catalog,*id),position);
            }
        }
    }
}
