const PAIRS: &[(&str, &str)] = &[
    ("Hello", "你好"),
    ("Hello world", "你好，世界"),
    ("Good morning", "早上好"),
    ("Good night", "晚安"),
    ("Thank you", "谢谢"),
    ("You're welcome", "不客气"),
    ("See you tomorrow", "明天见"),
    ("Goodbye", "再见"),
    ("How are you?", "你好吗？"),
    ("Nice to meet you", "很高兴认识你"),
    ("Please keep me posted.", "请随时告知我最新进展。"),
    ("Please check the network connection.", "请检查网络连接。"),
    (
        "Please check the network connection and try again.",
        "请检查网络连接，然后重试。",
    ),
    ("Translation", "翻译"),
    ("Test", "测试"),
    ("I love you", "我爱你"),
];
fn key(s: &str) -> String {
    s.trim()
        .trim_end_matches(['.', '!', '?', '。', '！', '？'])
        .replace('，', ",")
        .replace([',', ' '], "")
        .to_lowercase()
}
pub fn local(s: &str) -> Option<String> {
    let q = key(s);
    PAIRS.iter().find_map(|&(a, b)| {
        if q == key(a) {
            Some(b.into())
        } else if q == key(b) {
            Some(a.into())
        } else {
            None
        }
    })
}
pub fn chinese(s: &str) -> bool {
    s.chars().any(crate::readings::is_han)
}
#[test]
fn both_directions() {
    assert_eq!(local(" Hello! ").unwrap(), "你好");
    assert_eq!(local("你好，世界！").unwrap(), "Hello world");
    assert_eq!(local("unknown"), None);
    assert!(chinese("使用 Rust"));
}
