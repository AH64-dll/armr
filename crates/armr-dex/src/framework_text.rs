//! Small public string catalog taken from Android's compiled framework resources.
use armr_package::ResourceLocale;
pub(super) fn get(id: u32, locale: Option<ResourceLocale>) -> Option<&'static str> {
    let l = locale.map(|v| v.language()).unwrap_or(*b"en");
    let c = locale.map(|v| v.country()).unwrap_or([0, 0]);
    if c == *b"XA" || c == *b"XB" || c == *b"XC" {
        return None;
    }
    let col = match &l {
        b"en" => 0,
        b"ar" => 1,
        b"de" => 2,
        b"fr" => 3,
        b"es" => 4,
        _ => return None,
    };
    Some(
        match id {
            0x01040000 => ["Cancel", "إلغاء", "Abbrechen", "Annuler", "Cancelar"],
            0x01040001 => ["Copy", "نسخ", "Kopieren", "Copier", "Copiar"],
            0x01040003 => ["Cut", "قص", "Ausschneiden", "Couper", "Cortar"],
            0x01040009 => ["Cancel", "إلغاء", "Abbrechen", "Annuler", "Cancelar"],
            0x0104000a => ["OK", "حسنًا", "OK", "OK", "Aceptar"],
            0x0104000b => ["Paste", "لصق", "Einfügen", "Coller", "Pegar"],
            0x0104000d => [
                "Select all",
                "تحديد الكل",
                "Alles auswählen",
                "Tout sélectionner",
                "Seleccionar todo",
            ],
            0x01040013 => ["OK", "حسنًا", "Ok", "OK", "Aceptar"],
            _ => return None,
        }[col],
    )
}
