use crate::{core::Action, tools::Row};
fn factor(unit: &str) -> Option<(&'static str, f64)> {
    Some(match unit {
        "m2" | "m²" | "平方米" => ("area", 1.),
        "km2" | "km²" | "平方公里" => ("area", 1e6),
        "ha" | "公顷" => ("area", 1e4),
        "亩" => ("area", 10000. / 15.),
        "ml" | "毫升" => ("volume", 0.001),
        "l" | "升" => ("volume", 1.),
        "m3" | "m³" | "立方米" => ("volume", 1000.),
        "km/h" | "kmh" => ("speed", 1.),
        "m/s" => ("speed", 3.6),
        "mph" => ("speed", 1.609344),
        "tb" => ("data", 1e12),
        "tib" => ("data", 1099511627776.),
        "斤" => ("mass", 500.),
        "mm" => ("length", 0.001),
        "cm" => ("length", 0.01),
        "m" | "米" => ("length", 1.),
        "km" | "公里" => ("length", 1000.),
        "in" => ("length", 0.0254),
        "ft" => ("length", 0.3048),
        "mi" => ("length", 1609.344),
        "mg" => ("mass", 0.001),
        "g" | "克" => ("mass", 1.),
        "kg" | "公斤" => ("mass", 1000.),
        "lb" => ("mass", 453.59237),
        "oz" => ("mass", 28.349523125),
        "ms" => ("time", 0.001),
        "s" => ("time", 1.),
        "min" | "分钟" => ("time", 60.),
        "h" | "小时" => ("time", 3600.),
        "day" | "天" => ("time", 86400.),
        "b" => ("data", 1.),
        "kb" => ("data", 1e3),
        "mb" => ("data", 1e6),
        "gb" => ("data", 1e9),
        "kib" => ("data", 1024.),
        "mib" => ("data", 1048576.),
        "gib" => ("data", 1073741824.),
        _ => return None,
    })
}
fn convert(term: &str) -> Option<String> {
    let term = term.to_ascii_lowercase();
    let parts: Vec<_> = term.split_whitespace().collect();
    let (n, src, dst) = match parts.as_slice() {
        [n, a, b] | [n, a, "to" | "转", b] => (n.parse::<f64>().ok()?, *a, *b),
        _ => return None,
    };
    let result = if matches!(src, "c" | "f" | "k") {
        let c = match src {
            "f" => (n - 32.) / 1.8,
            "k" => n - 273.15,
            _ => n,
        };
        if c < -273.15 {
            return None;
        }
        match dst {
            "c" => c,
            "f" => c * 1.8 + 32.,
            "k" => c + 273.15,
            _ => return None,
        }
    } else {
        let (from, a) = factor(src)?;
        let (to, b) = factor(dst)?;
        if from != to {
            return None;
        }
        n * a / b
    };
    if !result.is_finite() {
        return None;
    }
    let value = if result.abs() < 1e-9 && result != 0. {
        result.to_string()
    } else {
        format!("{result:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Some(format!("{value} {dst}"))
}
pub fn rows(term: &str) -> Vec<Row> {
    vec![match convert(term) {
        Some(s) => (s.clone(), "Enter 复制 / Copy".into(), Action::Text(s)),
        None => (
            "单位换算 · 长度、重量、温度、时间、容量、面积、体积、速度".into(),
            ":unit 1 km to m   ·   :unit 32 F C   ·   :unit 1 GiB MiB".into(),
            Action::Ignore,
        ),
    }]
}
#[test]
fn conversions() {
    assert_eq!(convert("1 km to m").unwrap(), "1000 m");
    assert_eq!(convert("32 F C").unwrap(), "0 c");
    assert_eq!(convert("1 GiB MiB").unwrap(), "1024 mib");
    assert!(convert("2 kg m").is_none());
    assert_eq!(convert("1 公顷 转 亩").unwrap(), "15 亩");
    assert_eq!(convert("36 km/h m/s").unwrap(), "10 m/s");
    assert_eq!(convert("1 m³ l").unwrap(), "1000 l");
    assert!(convert("nan g kg").is_none());
}
