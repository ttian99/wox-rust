// Translate the launcher shorthand before Everything applies its result limit.
pub fn native(raw: &str) -> Option<&str> {
    crate::core::arguments(raw.trim(), ":es").map(str::trim_start)
}
pub fn explicit(raw: &str) -> bool {
    native(raw).is_some() || request(raw).is_some()
}
pub fn request(raw: &str) -> Option<&str> {
    let q = raw.trim();
    if q == ":file" {
        Some("")
    } else {
        q.strip_prefix(":file ").map(str::trim)
    }
}
pub fn compile(term: &str) -> Result<String, &'static str> {
    plan(term).map(|p| p.0)
}
pub fn plan(term: &str) -> Result<(String, Option<u32>), &'static str> {
    let mut sort = None;
    let mut query = vec!["file:".to_owned()];
    for word in words(term)? {
        let lower = word.to_ascii_lowercase();
        let Some((key, value)) = lower.split_once(':') else {
            query.push(word.into());
            continue;
        };
        let filter = match key {
            "type" if matches!(value, "folder" | "file") => {
                query[0] = format!("{value}:");
                continue;
            }
            "type" | "ext" => {
                let ext = match if key == "ext" { "" } else { value } {
                    "code" => "rs;js;ts;py;cpp;c;h;java;go;html;css;json",
                    "app" => "exe;lnk;msi;bat;cmd",
                    "sheet" => "xls;xlsx;csv;ods",
                    "text" => "txt;md;log;ini",
                    "image" => "jpg;jpeg;png;gif;webp;bmp;svg;heic",
                    "video" => "mp4;mkv;avi;mov;webm;wmv",
                    "audio" => "mp3;wav;flac;aac;m4a;ogg",
                    "doc" => "pdf;doc;docx;xls;xlsx;ppt;pptx;txt;md",
                    "archive" => "zip;7z;rar;tar;gz",
                    _ if value
                        .split(';')
                        .all(|s| !s.is_empty() && s.chars().all(char::is_alphanumeric)) =>
                    {
                        value
                    }
                    _ => return Err("type:pdf / type:image / ext:png;jpg"),
                };
                format!("ext:{ext}")
            }
            "in" | "parent" => {
                let raw = word.split_once(':').unwrap().1;
                let dir = raw
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(raw);
                if !std::path::Path::new(dir).is_absolute() || dir.contains('"') {
                    return Err(r#"in:"C:\My Files" / parent:C:\Work"#);
                }
                let dir = dir.trim_end_matches(['\\', '/']).replace('/', "\\");
                let prefix = if key == "parent" { "parent:" } else { "" };
                format!(r#"{prefix}"{dir}\""#)
            }
            "sort" => {
                let desc = value.starts_with('-');
                let base = match value.strip_prefix('-').unwrap_or(value) {
                    "name" => 1,
                    "path" => 3,
                    "size" => 5,
                    "time" | "modified" => 13,
                    _ => return Err("sort:name / sort:path / sort:-size / sort:-time"),
                };
                sort = Some(base + u32::from(desc));
                continue;
            }
            "min" | "max" | "size" => {
                let number = value.trim_start_matches(['<', '>', '=']);
                let unit = number.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
                if !matches!(
                    &value[..value.len() - number.len()],
                    "" | "<" | ">" | "<=" | ">=" | "="
                ) || !matches!(unit, "" | "b" | "kb" | "mb" | "gb" | "tb")
                    || !number[..number.len() - unit.len()]
                        .parse::<f64>()
                        .is_ok_and(f64::is_finite)
                {
                    return Err("size:>10mb / size:<1gb");
                }
                match key {
                    "min" | "max" if number != value => return Err("min:1mb max:1gb"),
                    "min" => format!("size:>={value}"),
                    "max" => format!("size:<={value}"),
                    _ => word.into(),
                }
            }
            "created" | "dc" if !value.is_empty() => format!("dc:{value}"),
            "created" | "dc" => return Err("created:today / created:thisweek"),
            "modified" | "dm" if !value.is_empty() => format!("dm:{value}"),
            "modified" | "dm" => return Err("modified:today / modified:thisweek"),
            _ => word.into(),
        };
        query.push(filter);
    }
    Ok((query.join(" "), sort))
}
pub fn words(term: &str) -> Result<Vec<&str>, &'static str> {
    let mut quoted = false;
    let parts = term
        .split(|c: char| {
            if c == '"' {
                quoted = !quoted
            }
            !quoted && c.is_whitespace()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if quoted {
        Err("缺少结束引号 / Unclosed quote")
    } else {
        Ok(parts)
    }
}
#[test]
fn file_query() {
    assert_eq!(
        compile(request(":file 项目 type:pdf size:>10mb modified:today").unwrap()).unwrap(),
        "file: 项目 ext:pdf size:>10mb dm:today"
    );
    assert!(compile("type:image").unwrap().contains("png"));
    assert!(compile("size:>mb").is_err());
    assert!(compile("type:").is_err());
    assert_eq!(request("ext:pdf"), None);
}

#[test]
fn advanced_queries() {
    assert_eq!(
        native(r#":es  "A B" | folder: !ext:zip"#),
        Some(r#""A B" | folder: !ext:zip"#)
    );
    assert!(!explicit(":escape"));
    assert_eq!(
        plan(r#"in:"C:\Folder A" type:folder sort:-time"#).unwrap(),
        (r#"folder: "C:\Folder A\""#.into(), Some(14))
    );
    assert_eq!(
        compile("ext:doc min:1kb max:2MB created:today").unwrap(),
        "file: ext:doc size:>=1kb size:<=2mb dc:today"
    );
    for (key, id) in [("name", 1), ("path", 3), ("size", 5), ("time", 13)] {
        for (sign, delta) in [("", 0), ("-", 1)] {
            assert_eq!(
                plan(&format!("sort:{sign}{key}")).unwrap().1,
                Some(id + delta)
            );
        }
    }
    for bad in [
        "sort:none",
        "in:relative",
        "max:>1mb",
        "created:",
        "parent:\"C:\\oops",
    ] {
        assert!(plan(bad).is_err(), "{bad}");
    }
}
