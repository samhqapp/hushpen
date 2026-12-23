"""Builds app/src/main/assets/emoji.txt from Unicode's emoji list and CLDR's English search words.

usage: python3 emoji.py <folder with emoji-test.txt, en.xml and en-derived.xml>
  emoji-test.txt   https://unicode.org/Public/emoji/latest/emoji-test.txt
  en.xml           https://github.com/unicode-org/cldr/blob/main/common/annotations/en.xml
  en-derived.xml   https://github.com/unicode-org/cldr/blob/main/common/annotationsDerived/en.xml

Lines: "# title" starts a category. Others are: emoji, tab, the same emoji with ~ where a skin tone goes
(empty when it has none), tab, name, "|", more search words.
"""
import re
import sys
import xml.etree.ElementTree as xml
from pathlib import Path

TITLES = {
    "Smileys & Emotion": "Smileys & People", "People & Body": "Smileys & People", "Animals & Nature": "Animals & Nature",
    "Food & Drink": "Food & Drink", "Activities": "Activity", "Travel & Places": "Travel & Places", "Objects": "Objects",
    "Symbols": "Symbols", "Flags": "Flags",
}
TONES = [chr(code) for code in range(0x1F3FB, 0x1F400)]
plain = lambda text: text.replace("\ufe0f", "")

source = Path(sys.argv[1])
names, words = {}, {}
for file in ("en-derived.xml", "en.xml"):
    for entry in xml.parse(source / file).iter("annotation"):
        (names if entry.get("type") == "tts" else words)[plain(entry.get("cp"))] = entry.text

groups, toned = {}, {}
for line in (source / "emoji-test.txt").read_text().splitlines():
    if line.startswith("# group: "):
        group = groups.setdefault(TITLES.get(line[9:], ""), [])
    match = re.match(r"([0-9A-F ]+?) +; fully-qualified +# \S+ E[\d.]+ (.+)", line)
    if not match:
        continue
    text = "".join(chr(int(code, 16)) for code in match[1].split())
    used = {tone for tone in TONES if tone in text}
    if not used:
        group.append((text, match[2]))
    elif used == {TONES[0]}:
        template = text.replace(TONES[0], "~")
        toned[plain(template.replace("~", ""))] = template

out = []
for title in dict.fromkeys(TITLES.values()):
    out.append(f"# {title}")
    for text, spare in groups[title]:
        name = names.get(plain(text), spare)
        more = [word.strip() for word in words.get(plain(text), "").split("|")]
        known = set(re.findall(r"\w+", name.lower()))
        more = [word for word in more if word and not set(re.findall(r"\w+", word.lower())) <= known]
        out.append(f"{text}\t{toned.get(plain(text), '')}\t{name}|{' '.join(more)}")
target = Path(__file__).parent / "app/src/main/assets/emoji.txt"
target.parent.mkdir(exist_ok=True)
target.write_text("\n".join(out) + "\n")
print(len(out), "lines,", target.stat().st_size, "bytes,", sum(1 for line in out if "~" in line), "with skin tones")
