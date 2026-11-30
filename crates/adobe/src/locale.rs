use crate::ae;
use std::ffi::CString;

#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationTextEncoding() -> u32;
}

pub(crate) fn japanese(input: ae::InData) -> bool {
    if input.is_premiere() {
        premiere_language().is_some_and(|language| language.starts_with("ja"))
    } else {
        ae::pf::suites::App::new()
            .and_then(|suite| suite.language())
            .is_ok_and(|language| language.starts_with("ja"))
    }
}

pub(crate) fn japanese_encoder(input: ae::InData) -> Option<impl Fn(&str) -> Option<CString>> {
    if !japanese(input) {
        return None;
    }
    let is_premiere = input.is_premiere();

    #[cfg(windows)]
    let encoding = {
        use windows_sys::Win32::Globalization::{CP_UTF8, GetACP, GetOEMCP};

        if is_premiere {
            unsafe { GetACP() }
        } else if input.is_after_effects() && windows_product_version() == Some([26, 5, 3]) {
            // AE 26.5.3 は一部の従来文字列を UTF-8 と解釈する。
            CP_UTF8
        } else {
            unsafe { GetOEMCP() }
        }
    };
    #[cfg(target_os = "macos")]
    let encoding = if is_premiere {
        objc2_core_foundation::CFString::system_encoding()
    } else {
        unsafe { GetApplicationTextEncoding() }
    };

    Some(move |text: &str| encode(text, encoding))
}

fn encode(text: &str, encoding: u32) -> Option<CString> {
    #[cfg(windows)]
    let bytes = encode_windows(text, encoding)?;
    #[cfg(target_os = "macos")]
    let bytes = {
        use objc2_core_foundation::{CFRange, CFString};
        let source = CFString::from_str(text);
        let length = source.length();
        let size = CFString::maximum_size_for_encoding(length, encoding);
        let mut bytes = vec![0_u8; usize::try_from(size).ok()?];
        let mut used = 0;
        let converted = unsafe {
            CFString::bytes(
                &source,
                CFRange::new(0, length),
                encoding,
                0,
                false,
                bytes.as_mut_ptr(),
                size,
                &mut used,
            )
        };
        if converted != length {
            return None;
        }
        bytes.truncate(used as usize);
        bytes
    };
    CString::new(bytes).ok()
}

#[cfg(windows)]
fn encode_windows(text: &str, code_page: u32) -> Option<Vec<u8>> {
    use std::ptr::null;
    use windows_sys::Win32::Globalization::{CP_UTF8, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte};
    if code_page == CP_UTF8 {
        return Some(text.as_bytes().to_vec());
    }
    let source: Vec<u16> = text.encode_utf16().collect();
    let mut bytes = vec![0_u8; source.len() * 4];
    let mut lossy = 0;
    let len = unsafe {
        WideCharToMultiByte(
            code_page,
            WC_NO_BEST_FIT_CHARS,
            source.as_ptr(),
            source.len() as i32,
            bytes.as_mut_ptr(),
            bytes.len() as i32,
            null(),
            &mut lossy,
        )
    };
    if len == 0 || lossy != 0 {
        return None;
    }
    bytes.truncate(len as usize);
    Some(bytes)
}

#[cfg(all(test, windows))]
mod tests {
    use super::encode_windows;

    #[test]
    fn japanese_labels_require_a_lossless_code_page() {
        const TEXT: &str = "手動|手持ち";
        assert_eq!(
            encode_windows(TEXT, 932).as_deref(),
            Some(&b"\x8e\xe8\x93\xae|\x8e\xe8\x8e\x9d\x82\xbf"[..]),
        );
        for code_page in [437, 1252] {
            assert_eq!(encode_windows(TEXT, code_page), None);
        }
        assert_eq!(
            encode_windows(TEXT, 65001).as_deref(),
            Some(TEXT.as_bytes())
        );
    }
}

#[cfg(windows)]
fn windows_product_version() -> Option<[u32; 3]> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null_mut, read_unaligned};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows_sys::core::w;

    // PF_InData.version は効果 API の版。設定を保存するキーには実行中の製品の版を使う。
    let path = std::env::current_exe().ok()?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), null_mut()) };
    if size == 0 {
        return None;
    }
    let mut buffer = vec![0_u8; size as usize];
    let mut data = null_mut();
    let mut length = 0;
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) } == 0
        || unsafe { VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut data, &mut length) } == 0
        || data.is_null()
        || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
    {
        return None;
    }
    let version = unsafe { read_unaligned(data.cast::<VS_FIXEDFILEINFO>()) };
    Some([
        version.dwProductVersionMS >> 16,
        version.dwProductVersionMS & 0xffff,
        version.dwProductVersionLS >> 16,
    ])
}

#[cfg(windows)]
fn premiere_language() -> Option<String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::core::w;

    let [major, ..] = windows_product_version()?;
    let key: Vec<u16> = format!("Software\\Adobe\\Premiere Pro\\{major}.0")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut language = [0_u16; 16];
    let mut size = std::mem::size_of_val(&language) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            w!("Language"),
            RRF_RT_REG_SZ,
            null_mut(),
            language.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 {
        return None;
    }
    let end = language.iter().position(|&unit| unit == 0)?;
    String::from_utf16(&language[..end]).ok()
}

#[cfg(target_os = "macos")]
fn premiere_language() -> Option<String> {
    use objc2_core_foundation::{CFBundle, CFPreferencesCopyAppValue, CFString};

    let bundle = CFBundle::main_bundle()?;
    let version = bundle
        .value_for_info_dictionary_key(Some(&CFString::from_str("CFBundleShortVersionString")))?;
    let version = version.downcast_ref::<CFString>()?.to_string();
    let major = version.split('.').next()?.parse::<u32>().ok()?;
    let domain = CFString::from_str(&format!("com.Adobe.Premiere Pro.{major}.0"));
    let language = CFPreferencesCopyAppValue(&CFString::from_str("Language"), &domain)?;
    Some(language.downcast_ref::<CFString>()?.to_string())
}
