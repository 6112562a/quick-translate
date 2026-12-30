pub fn chinese(s: &str) -> bool {
    s.chars().any(crate::readings::is_han)
}
