// 系統字型列舉（DirectWrite）與中文簡繁轉換（Windows LCMapStringEx）

use std::path::PathBuf;
use windows::core::{w, ComInterface, PCWSTR};
use windows::Win32::Foundation::{BOOL, LPARAM};
use windows::Win32::Globalization::{
    GetUserDefaultLocaleName, LCMapStringEx, LCMAP_SIMPLIFIED_CHINESE, LCMAP_TRADITIONAL_CHINESE,
};
use windows::Win32::Graphics::DirectWrite::*;

/// 一個可用字型家族：家族顯示名稱、字型檔路徑、字型檔內的 face index（TTC 用）
#[derive(Clone)]
pub struct FontEntry {
    pub family: String,
    pub path: PathBuf,
    pub index: u32,
}

fn locale_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// 取在地化家族名稱：使用者預設語系 → zh-tw → en-us → 第一個
fn localized_family_name(names: &IDWriteLocalizedStrings, user_locale: &str) -> Option<String> {
    let locales: [&str; 3] = [user_locale, "zh-tw", "en-us"];
    let mut idx = 0u32;
    let mut chosen: Option<u32> = None;
    for loc in locales {
        let wide: Vec<u16> = loc.encode_utf16().chain(std::iter::once(0)).collect();
        let mut found = BOOL(0);
        if unsafe {
            names
                .FindLocaleName(PCWSTR(wide.as_ptr()), &mut idx, &mut found)
                .is_ok()
        } && found.as_bool()
        {
            chosen = Some(idx);
            break;
        }
    }
    let index = match chosen {
        Some(i) => i,
        None => {
            if unsafe { names.GetCount() } == 0 {
                return None;
            }
            0
        }
    };
    let len = unsafe { names.GetStringLength(index) }.ok()? as usize;
    let mut buf = vec![0u16; len + 1];
    unsafe { names.GetString(index, &mut buf) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// 用 DirectWrite 列出所有已安裝字型家族（每個家族取標準字重對應的檔案）
pub fn enumerate_system_fonts() -> Vec<FontEntry> {
    let mut out = Vec::new();
    unsafe {
        let mut locale_buf = [0u16; 85];
        let n = GetUserDefaultLocaleName(&mut locale_buf);
        let user_locale = if n > 0 {
            locale_string(&locale_buf)
        } else {
            "en-us".to_string()
        };

        let Ok(factory) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else {
            return out;
        };
        let mut collection: Option<IDWriteFontCollection> = None;
        if factory
            .GetSystemFontCollection(&mut collection, false)
            .is_err()
        {
            return out;
        }
        let Some(collection) = collection else {
            return out;
        };

        let count = collection.GetFontFamilyCount();
        for i in 0..count {
            let Ok(family) = collection.GetFontFamily(i) else {
                continue;
            };
            let Ok(names) = family.GetFamilyNames() else {
                continue;
            };
            let Some(name) = localized_family_name(&names, &user_locale) else {
                continue;
            };
            let Ok(font) = family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            ) else {
                continue;
            };
            let Ok(face) = font.CreateFontFace() else {
                continue;
            };
            let mut file_count = 0u32;
            if face.GetFiles(&mut file_count, None).is_err() || file_count == 0 {
                continue;
            }
            let mut files: Vec<Option<IDWriteFontFile>> = vec![None; file_count as usize];
            if face.GetFiles(&mut file_count, Some(files.as_mut_ptr())).is_err() {
                continue;
            }
            let Some(Some(file)) = files.into_iter().next() else {
                continue;
            };
            let Ok(loader) = file.GetLoader() else {
                continue;
            };
            let Ok(local): Result<IDWriteLocalFontFileLoader, _> = loader.cast() else {
                continue;
            };
            let mut key: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut key_size = 0u32;
            if file.GetReferenceKey(&mut key, &mut key_size).is_err() || key.is_null() {
                continue;
            }
            let Ok(len) = local.GetFilePathLengthFromKey(key as *const _, key_size) else {
                continue;
            };
            let mut path_buf = vec![0u16; len as usize + 1];
            if local
                .GetFilePathFromKey(key as *const _, key_size, &mut path_buf)
                .is_err()
            {
                continue;
            }
            let path = String::from_utf16_lossy(&path_buf[..len as usize]);
            out.push(FontEntry {
                family: name,
                path: PathBuf::from(path),
                index: face.GetIndex(),
            });
        }
    }
    out.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));
    out.dedup_by(|a, b| a.family.eq_ignore_ascii_case(&b.family));
    out
}

/// 中文簡繁轉換（字元層級，使用 Windows LCMapStringEx）
pub fn convert_chinese(text: &str, to_traditional: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let src: Vec<u16> = text.encode_utf16().collect();
    let (locale, flags) = if to_traditional {
        (w!("zh-TW"), LCMAP_TRADITIONAL_CHINESE)
    } else {
        (w!("zh-CN"), LCMAP_SIMPLIFIED_CHINESE)
    };
    unsafe {
        let need = LCMapStringEx(locale, flags, &src, None, None, None, LPARAM(0));
        if need <= 0 {
            return text.to_string();
        }
        let mut dst = vec![0u16; need as usize];
        let got = LCMapStringEx(locale, flags, &src, Some(&mut dst), None, None, LPARAM(0));
        if got <= 0 {
            return text.to_string();
        }
        String::from_utf16_lossy(&dst[..got as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerate_fonts_not_empty() {
        let fonts = enumerate_system_fonts();
        eprintln!("字型數量：{}", fonts.len());
        assert!(fonts.len() > 10, "應列出多個系統字型");
        assert!(fonts.iter().any(|f| f.family.contains("YaHei") || f.family.contains("雅黑") || f.family.contains("正黑")));
        for f in fonts.iter().take(5) {
            eprintln!("  {} -> {} (index {})", f.family, f.path.display(), f.index);
        }
    }

    #[test]
    fn convert_chinese_both_ways() {
        let s = "会议记录软件";
        let t = convert_chinese(s, true);
        eprintln!("簡→繁：{s} -> {t}");
        assert_eq!(t, "會議記錄軟件"); // LCMapStringEx 為字元層級轉換
        let back = convert_chinese(&t, false);
        eprintln!("繁→簡：{t} -> {back}");
        assert_eq!(back, s);
    }
}
