// Translate the launcher shorthand before Everything applies its result limit.
pub fn request(raw: &str) -> Option<&str> {
    let q = raw.trim();
    if q == ":file" {
        Some("")
    } else {
        q.strip_prefix(":file ").map(str::trim)
    }
}
pub fn compile(term: &str) -> Result<String, &'static str> {
    let mut query = vec!["file:".to_owned()];
    for word in term.split_whitespace() {
        let lower = word.to_ascii_lowercase();
        let Some((key, value)) = lower.split_once(':') else {
            query.push(word.into());
            continue;
        };
        let filter = match key {
            "type" | "ext" => {
                let ext = match value {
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
            "size" => {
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
                word.into()
            }
            "modified" | "dm" if !value.is_empty() => format!("dm:{value}"),
            "modified" | "dm" => return Err("modified:today / modified:thisweek"),
            _ => word.into(),
        };
        query.push(filter);
    }
    Ok(query.join(" "))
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
