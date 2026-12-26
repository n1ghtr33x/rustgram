"""Writes list.txt and emoji-space.ttf from Telegram Desktop's lib_ui/emoji.txt.

list.txt has one emoji per line in the order of the sprite sheets, after a tag:
0-7 is the picker category, "-" is a variant that the picker leaves out.

emoji-space.ttf has an empty glyph as wide as an emoji (U+E000) and a zero-width
filler ("a"), so that text can be laid out with room for the pictures.

Usage: python generate.py path/to/emoji.txt   (needs fonttools)
"""
import os
import re
import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib.tables._g_l_y_f import Glyph

here = os.path.dirname(os.path.abspath(__file__))
text = open(sys.argv[1], encoding="utf-8").read().replace("\r", "")
files = [
    [
        [re.findall(r'"([^"]+)"', line) for line in part.split("\n") if '"' in line]
        for part in section.split("\n\n")
        if '"' in part
    ]
    for section in re.split(r"[=-]{8,}\n?", text)
]
files = [section for section in files if section]
full, plain, _, other = files

variants = {line[0]: line[1:] for part in full for line in part if len(line) in (6, 26)}
coloured = re.compile("[\U0001F3FB-\U0001F3FF]")
variants = {k: v for k, v in variants.items() if all(coloured.search(e) for e in v)}
bare = lambda emoji: emoji.replace("\uFE0F", "")

seen, lines = set(), []
def add(tag, emoji):
    if bare(emoji) not in seen:
        seen.add(bare(emoji))
        lines.append(f"{tag}\t{emoji}")

for index, part in enumerate(full):
    part = next((p for p in plain if p[0][0] == part[0][0]), part)
    for line in part:
        for emoji in line:
            add(index, emoji)
            for variant in variants.get(emoji, []):
                add("-", variant)
for part in other:
    for line in part:
        for emoji in line:
            add("-", emoji)
with open(os.path.join(here, "list.txt"), "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
print(len(lines), "emoji")

# 13px text has 18px emoji with 1px on both sides (emojiSize, emojiPadding).
UNIT = 1300
font = FontBuilder(UNIT, isTTF=True)
# GPUI derives the tab width from the space and fails on lines without one.
names = [".notdef", "emoji", "filler", "space"]
font.setupGlyphOrder(names)
font.setupCharacterMap({0xE000: "emoji", ord("a"): "filler", ord(" "): "space"})
font.setupGlyf({name: Glyph() for name in names})
font.setupHorizontalMetrics({".notdef": (0, 0), "emoji": (2000, 0), "filler": (0, 0), "space": (338, 0)})
ascent, descent = round(UNIT * 2189 / 2048), round(UNIT * 600 / 2048)  # as Open Sans
font.setupHorizontalHeader(ascent=ascent, descent=-descent)
font.setupNameTable({"familyName": "Rustgram Emoji", "styleName": "Regular"})
font.setupOS2(
    sTypoAscender=ascent, sTypoDescender=-descent, sTypoLineGap=0,
    usWinAscent=ascent, usWinDescent=descent,
)
font.setupPost()
font.save(os.path.join(here, "emoji-space.ttf"))
