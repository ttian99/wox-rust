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
const URL_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');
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
    let (numeric, is_ms) = if let Some(n) = s.strip_suffix("ms") {
        (n, true)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, false)
    } else {
        (s, s.trim_start_matches(['-', '+']).len() >= 13)
    };
    if let Ok(n) = numeric.parse::<i64>() {
        let ms = if is_ms { n } else { n.checked_mul(1000)? };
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
    let raw = s
        .strip_suffix(" UTC")
        .or_else(|| s.strip_suffix('Z'))
        .unwrap_or(s);
    let (stamp, frac) = raw
        .split_once('.')
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    // Reject swapped separators and malformed dates before calling Win32.
    if !stamp.is_ascii() || !(19..=20).contains(&stamp.len()) {
        return None;
    }
    let offset = stamp.len() - 19;
    for (i, ch) in stamp.bytes().enumerate() {
        let valid = match i.checked_sub(offset) {
            Some(4 | 7) => ch == b'-',
            Some(10) => matches!(ch, b' ' | b'T'),
            Some(13 | 16) => ch == b':',
            _ => ch.is_ascii_digit(),
        };
        if !valid {
            return None;
        }
    }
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
        Some(f) if f.len() == 3 && f.bytes().all(|x| x.is_ascii_digit()) => f.parse().ok()?,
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
fn copy(value: String, note: &str) -> Row {
    (
        value.clone(),
        format!("{note}  ·  Enter 复制 / Copy"),
        Action::Text(value),
    )
}
pub fn radix(value: &str) -> Vec<Row> {
    let raw = value.trim().to_ascii_lowercase();
    let (sign, raw) = raw
        .strip_prefix('-')
        .map_or(("", raw.as_str()), |n| ("-", n));
    let (base, digits) = match raw.get(..2) {
        Some("0x") => (16, &raw[2..]),
        Some("0o") => (8, &raw[2..]),
        Some("0b") => (2, &raw[2..]),
        _ => (10, raw),
    };
    let Some(n) = u128::from_str_radix(digits, base)
        .ok()
        .filter(|_| !digits.starts_with('+'))
    else {
        return vec![(
            "进制转换 / Base conversion".into(),
            ":base 255  ·  0xFF  ·  0b1010  ·  0o77".into(),
            Action::Ignore,
        )];
    };
    let sign = if n == 0 { "" } else { sign };
    vec![
        copy(format!("{sign}{n}"), "DEC"),
        copy(format!("{sign}0x{n:X}"), "HEX"),
        copy(format!("{sign}0b{n:b}"), "BIN"),
        copy(format!("{sign}0o{n:o}"), "OCT"),
    ]
}
const OPS: [(&str, &str); 10] = [
    ("form", "表单值编码"),
    ("unform", "表单值解码"),
    ("b64url", "Base64URL 编码"),
    ("un64url", "Base64URL 解码"),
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
    if op == "uuid" {
        let mut result = Vec::new();
        if let Some(n) = value
            .trim()
            .parse::<usize>()
            .ok()
            .or_else(|| value.trim().is_empty().then_some(1))
            .filter(|n| (1..=10).contains(n))
        {
            for _ in 0..n {
                if let Ok(g) = windows::core::GUID::new() {
                    let id = format!("{g:?}").to_ascii_lowercase();
                    result.push(copy(id.clone(), "UUID"));
                    if n == 1 {
                        result.push(copy(id.to_ascii_uppercase(), "UUID · 大写"));
                        result.push(copy(id.replace('-', ""), "UUID · 紧凑"));
                    }
                }
            }
        }
        if result.is_empty() {
            result.push(("UUID".into(), ":uuid 1–10".into(), Action::Ignore));
        }
        return result;
    }
    if op == "time" && value.trim().is_empty() {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        return vec![
            copy((ms / 1000).to_string(), "Unix 秒"),
            copy(ms.to_string(), "Unix 毫秒"),
            copy(time(&format!("{ms}ms")).unwrap_or_default(), "UTC"),
        ];
    }
    let value = match op {
        "time" => time(value.trim()),
        "b64" => encode(value),
        "un64" => decode(&value.split_ascii_whitespace().collect::<String>()),
        "b64url" => {
            encode(value).map(|s| s.trim_end_matches('=').replace('+', "-").replace('/', "_"))
        }
        "un64url" => {
            let data = value.trim();
            let mut padded = data.replace('-', "+").replace('_', "/");
            if !data.contains(['+', '/']) && (!data.contains('=') || data.len() % 4 == 0) {
                padded.push_str(&"=".repeat((4 - padded.len() % 4) % 4));
                decode(&padded)
            } else {
                None
            }
        }
        "form" => Some(url::form_urlencoded::byte_serialize(value.as_bytes()).collect()),
        "unform" => url_decode(&value.replace('+', " ")),
        "url" => Some(percent_encoding::utf8_percent_encode(value, URL_COMPONENT).to_string()),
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

fn rgb(term: &str) -> Option<[u8; 3]> {
    let raw = term.trim().to_ascii_lowercase();
    if let Some(hsl) = raw.strip_prefix("hsl(").and_then(|s| s.strip_suffix(')')) {
        let mut channels = hsl.split(',').map(str::trim);
        let h = channels.next()?.parse::<f64>().ok()?.rem_euclid(360.) / 60.;
        let s = channels.next()?.strip_suffix('%')?.parse::<f64>().ok()? / 100.;
        let l = channels.next()?.strip_suffix('%')?.parse::<f64>().ok()? / 100.;
        if !h.is_finite()
            || !(0.0..=1.0).contains(&s)
            || !(0.0..=1.0).contains(&l)
            || channels.next().is_some()
        {
            return None;
        }
        let chroma = (1. - (2. * l - 1.).abs()) * s;
        let x = chroma * (1. - (h % 2. - 1.).abs());
        let rgb = match h as u8 {
            0 => [chroma, x, 0.],
            1 => [x, chroma, 0.],
            2 => [0., chroma, x],
            3 => [0., x, chroma],
            4 => [x, 0., chroma],
            _ => [chroma, 0., x],
        };
        return Some(rgb.map(|c| ((c + l - chroma / 2.) * 255.).round() as u8));
    }
    let hex = raw.strip_prefix('#').unwrap_or(&raw);
    if matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let stride = hex.len() / 3;
        let mut result = [0; 3];
        for (i, v) in result.iter_mut().enumerate() {
            *v = u8::from_str_radix(&hex[i * stride..(i + 1) * stride], 16).ok()?
                * if stride == 1 { 17 } else { 1 };
        }
        return Some(result);
    }
    let parts = raw
        .strip_prefix("rgb(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(&raw);
    let parts = if parts.contains(',') {
        parts.split(',').map(str::trim).collect::<Vec<_>>()
    } else {
        parts.split_whitespace().collect()
    };
    let [r, g, b] = parts.as_slice() else {
        return None;
    };
    Some([r.parse().ok()?, g.parse().ok()?, b.parse().ok()?])
}
pub fn color(term: &str) -> Vec<Row> {
    let Some([r, g, b]) = rgb(term) else {
        return vec![(
            "颜色预览 / Color".into(),
            ":color #3af  ·  rgb(51,170,255)  ·  hsl(205,100%,60%)".into(),
            Action::Ignore,
        )];
    };
    let [x, y, z] = [r, g, b].map(|n| f64::from(n) / 255.);
    let hi = x.max(y).max(z);
    let lo = x.min(y).min(z);
    let delta = hi - lo;
    let light = (hi + lo) / 2.;
    let (hue, sat) = if delta == 0. {
        (0., 0.)
    } else {
        let h = if hi == x {
            (y - z) / delta
        } else if hi == y {
            (z - x) / delta + 2.
        } else {
            (x - y) / delta + 4.
        };
        (
            (60. * h).rem_euclid(360.),
            delta / (1. - (2. * light - 1.).abs()),
        )
    };
    let color = u32::from_le_bytes([r, g, b, 0]);
    [
        format!("#{r:02X}{g:02X}{b:02X}"),
        format!("rgb({r}, {g}, {b})"),
        format!("hsl({:.1}, {:.1}%, {:.1}%)", hue, sat * 100., light * 100.),
    ]
    .into_iter()
    .map(|s| {
        (
            s.clone(),
            "Enter 复制 / Copy".into(),
            Action::Swatch(s, color),
        )
    })
    .collect()
}

pub fn info(term: &str) -> Vec<Row> {
    use windows_sys::Win32::{System::SystemInformation::*, UI::WindowsAndMessaging::*};
    let mut rows = vec![copy(env!("CARGO_PKG_VERSION").into(), "Wox Rust")];
    unsafe {
        let mut sys = std::mem::zeroed();
        GetNativeSystemInfo(&mut sys);
        rows.push(copy(
            format!(
                "{} · {} logical",
                std::env::consts::ARCH,
                sys.dwNumberOfProcessors
            ),
            "CPU 逻辑处理器",
        ));
        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = std::mem::size_of_val(&mem) as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            rows.push(copy(
                format!(
                    "{:.2} / {:.2} GiB",
                    mem.ullAvailPhys as f64 / 1073741824.,
                    mem.ullTotalPhys as f64 / 1073741824.
                ),
                "内存 可用/总量 · RAM",
            ));
        }
        let mins = GetTickCount64() / 60000;
        rows.push(copy(
            format!("{}d {}h {}m", mins / 1440, mins / 60 % 24, mins % 60),
            "运行时间 · Uptime",
        ));
        rows.push(copy(
            format!(
                "{} × {}",
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN)
            ),
            "主屏分辨率 · Screen",
        ));
    }
    let filter = term.trim().to_lowercase();
    rows.retain(|(value, label, _)| format!("{value} {label}").to_lowercase().contains(&filter));
    if rows.is_empty() {
        rows.push((
            "系统信息 / System info".into(),
            ":info CPU / RAM / uptime / screen".into(),
            Action::Ignore,
        ));
    }
    rows
}

#[test]
fn developer_conversions() {
    assert_eq!(radix("-0b101")[1].0, "-0x5");
    assert_eq!(radix("0o77")[0].0, "63");
    assert_eq!(
        radix(&u128::MAX.to_string())[1].0,
        format!("0x{}", "F".repeat(32))
    );
    for invalid in ["0x🙂", "0b102", "中文", "0o8"] {
        assert!(matches!(radix(invalid)[0].2, Action::Ignore));
    }
    assert_eq!(rows("time").len(), 3);
    assert_eq!(time("-1ms").unwrap(), "1969-12-31 23:59:59.999 UTC");
    assert_eq!(time("1970-01-01T00:00:00Z").unwrap(), "0");
    assert_eq!(
        rows("uuid 10")
            .iter()
            .map(|r| &r.0)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        10
    );
    assert!(matches!(rows("uuid 11")[0].2, Action::Ignore));
    for (enc, dec) in [
        ("b64url", "un64url"),
        ("b64", "un64"),
        ("url", "unurl"),
        ("form", "unform"),
    ] {
        let raw = " a+b: /🙂中文~";
        let encoded = &rows(&format!("{enc} {raw}"))[0].0;
        assert_eq!(rows(&format!("{dec} {encoded}"))[0].0, raw);
    }
    assert_eq!(rows("url ~-._")[0].0, "~-._");
    assert_eq!(rows("unurl a+b")[0].0, "a+b");
    assert_eq!(rows("unform a+b")[0].0, "a b");
    for q in ["unurl %00", "unform %ff", "un64url a", "un64 !!!!"] {
        assert!(matches!(rows(q)[0].2, Action::Ignore));
    }
}
#[test]
fn colors() {
    assert_eq!(rgb("#3aF"), Some([51, 170, 255]));
    assert_eq!(rgb("hsl(-120,100%,50%)"), Some([0, 0, 255]));
    assert_eq!(rgb("hsl(0,101%,0%)"), None);
    for hex in ["#2374CF", "#FFFFFF", "#000000", "#00FF80", "#FF1050"] {
        assert_eq!(rgb(&color(hex)[2].0), rgb(hex));
    }
    assert_eq!(color("rgb(255, 0, 0)")[2].0, "hsl(0.0, 100.0%, 50.0%)");
    assert_eq!(color("0 0 255")[0].0, "#0000FF");
    assert_eq!(color("#fff")[2].0, "hsl(0.0, 0.0%, 100.0%)");
    for invalid in ["#12345", "＃红色", "rgb(0,,2)", "256 0 0"] {
        assert!(rgb(invalid).is_none());
    }
}

#[test]
fn malformed_tools() {
    for invalid in [
        "2025:01:02 13-14-15",
        "2023-02-29T00:00:00Z",
        "2024-01-01 00:00:00.+10",
        "9223372036854775807",
        "-9223372036854775808",
        "时间：📁",
    ] {
        assert!(time(invalid).is_none(), "{invalid}");
    }
    assert_eq!(time("2024-02-29T00:00:00.001Z").unwrap(), "1709164800001");
    for bad in ["0x+1", "-+1", "340282366920938463463374607431768211456"] {
        assert!(matches!(radix(bad)[0].2, Action::Ignore));
    }
    for bad in [
        "un64url ZZ",
        "unurl %",
        "unform %c0%80",
        "un64 AA==",
        "uuid 0",
        "uuid 9999999999999999999999",
    ] {
        assert!(matches!(rows(bad)[0].2, Action::Ignore), "{bad}");
    }
}
