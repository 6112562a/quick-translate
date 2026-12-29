"""Regenerate from pinyin.txt, words.txt (large_pinyin.txt), hanzi.tgz in argv[1]."""
from pathlib import Path
from datetime import date
from struct import pack
import json, sys, tarfile, zlib

src = Path(sys.argv[1])
dst = Path(__file__).resolve().parents[1] / 'data'
dst.mkdir(exist_ok=True)
def build(name, notice, entries):
    # Sorted variable-size records with an offset table for direct binary search.
    header = (notice + '\n').encode()
    offset = len(header) + 4 + 4 * (len(entries) + 1)
    data = bytearray()
    with (dst / name).open("wb") as file:
        file.write(header)
        file.write(pack('<I', len(entries)))
        for word, value in sorted(entries.items()):
            file.write(pack('<I', offset + len(data)))
            data.extend(word.encode() + b'\0' + value)
        file.write(pack('<I', offset + len(data)))
        file.write(data)
    print(name, len(entries), len(data))

readings = {}
for line in (src / 'pinyin.txt').read_text('utf8').splitlines():
    if not line.startswith("U+"):
        continue
    code, text = line.split('#')[0].split(':')
    readings[chr(int(code[2:],16))] = text.strip().encode()
print('characters', len(readings))
for line in (src / 'words.txt').read_text('utf8').splitlines():
    if line.startswith('#') or not line.strip():
        continue
    word, text = line.split(': ', 1)
    if 1 < len(word) <= 12 and len(word) == len(text.split()):
        readings.setdefault(word, text.strip().encode())
for word, text in {
    "还款":"huán kuǎn","还钱":"huán qián","银行行长":"yín háng háng zhǎng",
    "行长":"háng zhǎng","还书":"huán shū","长安":"cháng ān","重新":"chóng xīn",
    "长大":"zhǎng dà","重量":"zhòng liàng","得很":"de hěn","了不起":"liǎo bu qǐ",
}.items():
    readings[word] = text.encode()
build("readings.bin", "Pinyin-data and phrase-pinyin-data (MIT), indexed UTF-8 with local corrections.", readings)
glyphs = {}
with tarfile.open(src / "hanzi.tgz") as t:
    assert t.extractfile('package/ARPHICPL.TXT').read() == (dst / 'ARPHICPL.TXT').read_bytes()
    for m in t:
        key = Path(m.name).stem
        if len(key) != 1 or not m.name.endswith('.json'):
            continue
        raw = t.extractfile(m).read()
        d = json.loads(raw)
        assert 0 < len(d['strokes']) == len(d['medians']) < 256
        glyphs[key] = bytes([len(d['strokes'])]) + zlib.compress(raw, 9)
build("strokes.bin", f"Arphic Public License | Modified {date.today()} by QuickTranslate: indexed, length-prefixed stroke counts, zlib compressed original Hanzi Writer Data 2.0.1 JSON. Copyright (C) 1999 Arphic Technology Co., Ltd. See ARPHICPL.TXT.", glyphs)
