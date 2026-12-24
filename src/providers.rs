#[cfg(feature = "pinyin")]
pub fn plain(s: &str) -> String {
    use pinyin::ToPinyin;
    let mut result = String::new();
    for c in s.chars() {
        if let Some(p) = c.to_pinyin() {
            result.push_str(p.plain())
        } else {
            result.push(c)
        }
    }
    result
}
#[cfg(all(test, feature = "pinyin"))]
#[test]
fn mixed() {
    assert_eq!(plain("微信 2"), "weixin 2")
}
