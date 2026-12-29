# 轻译离线汉字资源

本目录的两个索引在编译时嵌入程序，运行时不联网。请在分发时一并保留原始许可证、此说明及可独立使用的字形数据。

- 单字来自 [pinyin-data 0.16.2](https://github.com/mozillazg/pinyin-data) 的 pinyin.txt，版权与 MIT 许可见 [pinyin-LICENSE](pinyin-LICENSE)。
- 词组来自 [phrase-pinyin-data 0.20.1](https://github.com/mozillazg/phrase-pinyin-data) 的 large_pinyin.txt，版权与 MIT 许可见 [phrase-LICENSE](phrase-LICENSE)。仅索引长度为 2 至 12 字且音节数与字数一致的词组。同词优先保留首条读音，附少量常用词修正。
- 笔顺来自 [Hanzi Writer Data 2.0.1](https://registry.npmjs.org/hanzi-writer-data/-/hanzi-writer-data-2.0.1.tgz)，上游为 [Make Me a Hanzi](https://github.com/skishore/makemeahanzi) 和文鼎字形。Copyright © 1999 Arphic Technology Co., Ltd. 字形数据及其改编按 [Arphic Public License](ARPHICPL.TXT) 提供，无担保。可按该许可复制、修改和再分发。strokes.bin 为按字符索引、按字压缩的改编数据，内含修改日期、说明和完整原始字形 JSON。

## 重新生成

在单独的输入目录放入以上 pinyin.txt、重命名为 words.txt 的 large_pinyin.txt、重命名为 hanzi.tgz 的 npm 压缩包。保留 data 下三个许可证文件，在项目根目录执行 `python tools/build_data.py 输入目录`，再编译应用。

两个文件首行均为 UTF-8 说明，之后是小端 u32 记录数 N，接 N+1 个小端 u32 文件偏移。每条记录从对应偏移开始，到下一偏移前结束，键为 UTF-8 字符或词组，后跟零字节和数据。拼音索引值为 UTF-8 字符串。笔顺索引值首字节为笔画数，其余字节用 zlib 解压即可取得原始字形 JSON。
