use crate::{core::Action, tools::Row};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    Security::Cryptography::*,
    System::Time::*,
};
fn encode(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let mut len = (s.len().div_ceil(3) * 4 + 1) as u32;
    let mut buf = vec![0; len as usize];
    if unsafe {
        CryptBinaryToStringW(
            s.as_ptr(),
            s.len() as _,
            CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
            buf.as_mut_ptr(),
            &mut len,
        )
    } == 0
    {
        return None;
    }
    String::from_utf16(&buf[..len as usize]).ok()
}
fn decode(s: &str) -> Option<String> {
    if s.is_empty() || s.len() % 4 != 0 {
        return None;
    }
    let text: Vec<_> = s.encode_utf16().collect();
    let mut len = text.len() as u32;
    let mut out = vec![0; len as usize];
    if unsafe {
        CryptStringToBinaryW(
            text.as_ptr(),
            len,
            CRYPT_STRING_BASE64,
            out.as_mut_ptr(),
            &mut len,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return None;
    }
    out.truncate(len as usize);
    let raw = String::from_utf8(out).ok()?;
    (encode(&raw)?.as_str() == s).then_some(raw)
}
fn url_decode(s: &str) -> Option<String> {
    let mut bytes = s.bytes();
    while let Some(c) = bytes.next() {
        if c == b'%' && !(bytes.next()?.is_ascii_hexdigit() && bytes.next()?.is_ascii_hexdigit()) {
            return None;
        }
    }
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}
fn time(s: &str) -> Option<String> {
    const EPOCH: i64 = 11644473600000;
    if s.is_empty() {
        return Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs()
                .to_string(),
        );
    }
    if let Ok(n) = s.parse::<i64>() {
        let ms = if s.trim_start_matches('-').len() >= 13 {
            n
        } else {
            n.checked_mul(1000)?
        };
        let ticks = u64::try_from(ms.checked_add(EPOCH)?)
            .ok()?
            .checked_mul(10000)?;
        let ft = FILETIME {
            dwLowDateTime: ticks as _,
            dwHighDateTime: (ticks >> 32) as _,
        };
        let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
        if unsafe { FileTimeToSystemTime(&ft, &mut t) } == 0 {
            return None;
        }
        return Some(format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} UTC",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        ));
    }
    let raw = s.trim_end_matches(" UTC");
    let (stamp, frac) = raw
        .split_once('.')
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    let parts: Vec<u16> = stamp
        .split(['-', ' ', ':', 'T'])
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [year, month, day, hour, minute, second] = parts.as_slice() else {
        return None;
    };
    let ms = match frac {
        None => 0,
        Some(f) if f.len() == 3 => f.parse().ok()?,
        _ => return None,
    };
    let t = SYSTEMTIME {
        wYear: *year,
        wMonth: *month,
        wDay: *day,
        wDayOfWeek: 0,
        wHour: *hour,
        wMinute: *minute,
        wSecond: *second,
        wMilliseconds: ms,
    };
    let mut ft = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    if unsafe { SystemTimeToFileTime(&t, &mut ft) } == 0 {
        return None;
    }
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    let value = (ticks / 10000) as i64 - EPOCH;
    Some(if frac.is_some() { value } else { value / 1000 }.to_string())
}
const OPS: [(&str, &str); 6] = [
    ("uuid", "UUID"),
    ("time", "Unix 时间戳 ↔ UTC"),
    ("b64", "Base64 编码"),
    ("un64", "Base64 解码"),
    ("url", "URL 编码"),
    ("unurl", "URL 解码"),
];
#[test]
fn ime_separator() {
    let data = "Ａ：你好　📂";
    let result = rows(&format!("　b64　{data}"));
    assert!(matches!(&result[0].2,Action::Text(s) if decode(s).as_deref()==Some(data)));
}
pub fn rows(term: &str) -> Vec<Row> {
    let (op, value) = term
        .trim_start()
        .split_once(char::is_whitespace)
        .unwrap_or((term.trim(), ""));
    if !OPS.iter().any(|(key, _)| op == *key) {
        let list: Vec<_> = OPS
            .iter()
            .filter(|(key, _)| key.starts_with(op))
            .map(|(key, name)| {
                (
                    name.to_string(),
                    format!(":text {key}"),
                    Action::Restore(format!(":text {key} ")),
                )
            })
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    let value = match op {
        "uuid" => windows::core::GUID::new()
            .ok()
            .map(|g| format!("{g:?}").to_lowercase()),
        "time" => time(value.trim()),
        "b64" => encode(value),
        "un64" => decode(value),
        "url" => Some(
            percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        ),
        "unurl" => url_decode(value),
        _ => None,
    };
    vec![match value.filter(|s| !s.is_empty() && !s.contains('\0')) {
        Some(s) => (
            s.replace(['\r', '\n', '\t'], " "),
            "Enter 复制 / Copy".into(),
            Action::Text(s),
        ),
        None => (
            "请检查输入 / Check input".into(),
            ":text time 1700000000  ·  :text b64 你好".into(),
            Action::Ignore,
        ),
    }]
}
#[test]
fn conversions() {
    assert_eq!(decode(&encode("你好🪴").unwrap()).unwrap(), "你好🪴");
    assert!(decode("????").is_none());
    assert_eq!(url_decode("a%20b").unwrap(), "a b");
    assert!(url_decode("%zz").is_none());
    assert_eq!(time("0").unwrap(), "1970-01-01 00:00:00.000 UTC");
    assert_eq!(
        time(&time("1700000000123").unwrap()).unwrap(),
        "1700000000123"
    );
    assert!(time("2022-02-30 12:00:00").is_none());
    assert!(matches!(&rows("uuid")[0].2,Action::Text(s) if s.len()==36));
}
