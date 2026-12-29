use std::{io::Read, sync::OnceLock};

struct Index {
    data: &'static [u8],
    start: usize,
    len: usize,
}
fn number(data: &[u8], pos: usize) -> usize {
    u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize
}
impl Index {
    fn new(data: &'static [u8]) -> Self {
        let pos = data.iter().position(|b| *b == b'\n').unwrap() + 1;
        Self {
            data,
            len: number(data, pos),
            start: pos + 4,
        }
    }
    fn record(&self, i: usize) -> (&'static [u8], &'static [u8]) {
        let offset = self.start + i * 4;
        let record = &self.data[number(self.data, offset)..number(self.data, offset + 4)];
        let split = record.iter().position(|b| *b == 0).unwrap();
        (&record[..split], &record[split + 1..])
    }
    fn find(&self, key: &str) -> Option<&'static [u8]> {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let i = (lo + hi) / 2;
            let (k, v) = self.record(i);
            match k.cmp(key.as_bytes()) {
                std::cmp::Ordering::Equal => return Some(v),
                std::cmp::Ordering::Less => lo = i + 1,
                std::cmp::Ordering::Greater => hi = i,
            }
        }
        None
    }
}
fn readings(key: &str) -> Option<&'static str> {
    static TABLE: OnceLock<Index> = OnceLock::new();
    std::str::from_utf8(
        TABLE
            .get_or_init(|| Index::new(include_bytes!("../data/readings.bin")))
            .find(key)?,
    )
    .ok()
}
fn strokes() -> &'static Index {
    static TABLE: OnceLock<Index> = OnceLock::new();
    TABLE.get_or_init(|| Index::new(include_bytes!("../data/strokes.bin")))
}
#[derive(serde::Deserialize)]
pub struct Glyph {
    pub strokes: Vec<String>,
    pub medians: Vec<Vec<[f32; 2]>>,
}
pub fn glyph(c: char) -> Option<Glyph> {
    let row = strokes().find(c.encode_utf8(&mut [0; 4]))?;
    let decoder = flate2::read::ZlibDecoder::new(&row[1..]);
    serde_json::from_reader(decoder.take(512 * 1024)).ok()
}
#[cfg(test)]
pub fn count(c: char) -> usize {
    strokes()
        .find(c.encode_utf8(&mut [0; 4]))
        .map_or(0, |v| v[0] as usize)
}
pub fn is_han(c: char) -> bool {
    matches!(c as u32,0x3007|0x3400..=0x4dbf|0x4e00..=0x9fff|0xf900..=0xfaff|0x20000..=0x2ffff|0x30000..=0x3347f)
}
pub fn alternatives(c: char) -> Vec<&'static str> {
    readings(c.encode_utf8(&mut [0; 4]))
        .map(|s| s.split(',').collect())
        .unwrap_or_default()
}
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub ch: char,
    pub sound: &'static str,
}
pub fn annotate(mut text: &str) -> Vec<Reading> {
    let mut out = Vec::new();
    while let Some(c) = text.chars().next() {
        if !is_han(c) {
            text = &text[c.len_utf8()..];
            continue;
        }
        let mut ends = [0; 12];
        let mut n = 0;
        for (i, ch) in text.char_indices().take(12).take_while(|(_, v)| is_han(*v)) {
            ends[n] = i + ch.len_utf8();
            n += 1;
        }
        // Longest matching phrase wins. Never join text across punctuation.
        let (end, sounds) = ends[1..n]
            .iter()
            .rev()
            .find_map(|&end| readings(&text[..end]).map(|s| (end, s)))
            .unwrap_or_else(|| {
                (
                    ends[0],
                    readings(&text[..ends[0]])
                        .unwrap_or("—")
                        .split(',')
                        .next()
                        .unwrap(),
                )
            });
        out.extend(
            text[..end]
                .chars()
                .zip(sounds.split_whitespace())
                .map(|(ch, sound)| Reading { ch, sound }),
        );
        text = &text[end..]
    }
    out
}

#[test]
fn phrase_readings() {
    for (s, expected) in [
        ("银行，行走", "yín háng xíng zǒu"),
        ("音乐 / 快乐", "yīn yuè kuài lè"),
        ("重新 vs 重要", "chóng xīn zhòng yào"),
        ("银行行长", "yín háng háng zhǎng"),
        ("我喜欢学习中文", "wǒ xǐ huan xué xí zhōng wén"),
        ("重庆", "chóng qìng"),
    ] {
        assert_eq!(
            annotate(s)
                .iter()
                .map(|v| v.sound)
                .collect::<Vec<_>>()
                .join(" "),
            expected
        );
    }
    assert!(annotate("Rust 123").is_empty());
    assert_eq!(count('学'), 8);
    assert_eq!(count('你'), 7);
    assert!(glyph('A').is_none());
    assert_eq!(glyph('学').unwrap().medians.len(), 8);
}

#[test]
fn all_stroke_records_are_renderable() {
    for i in 0..strokes().len {
        let (key, row) = strokes().record(i);
        let c = std::str::from_utf8(key).unwrap().chars().next().unwrap();
        let drawing = crate::ink::load(c).unwrap_or_else(|| panic!("missing {c}"));
        assert_eq!(drawing.len(), row[0] as usize, "stroke count {c}");
    }
}
