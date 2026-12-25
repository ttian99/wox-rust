//! Count Unicode scalar values, non-whitespace characters and UTF-8 bytes locally.
fn main() {
    let request: serde_json::Value = serde_json::from_reader(std::io::stdin()).unwrap();
    assert_eq!(request["version"], 1);
    let input = request["query"].as_str().unwrap();
    let items: Vec<_> = [
        ("字符数", input.chars().count()),
        (
            "非空白字符",
            input.chars().filter(|c| !c.is_whitespace()).count(),
        ),
        ("UTF-8 字节", input.len()),
    ]
    .into_iter()
    .map(|(label, n)| serde_json::json!({"title":format!("{label} · {n}"),"text":n.to_string()}))
    .collect();
    println!("{}", serde_json::json!({"items":items}));
}
