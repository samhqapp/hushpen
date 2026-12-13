"""Homograph eval: misaki 0.9.4 with spaCy en_core_web_sm tags vs misaki with Hushpen's tags.

  python eval.py export final.tsv tokens.tsv   # spaCy tokens and tags, two lines per sentence
  HUSHPEN_TAGGER_IN=tokens.tsv HUSHPEN_TAGGER_OUT=ours.tsv cargo test -p hushpen-tts --release \
    --lib tag_file -- --ignored --nocapture      # our tags, one line per sentence
  python eval.py score final.tsv ours.tsv

Needs misaki[en] 0.9.4 with spacy and en_core_web_sm 3.8.0. A sentence counts as right when
the phonemes of the bracketed word are nearest to the expected reading among that word's
readings. tune-a.tsv and tune-b.tsv shaped `senses.rs`; final.tsv was written after tuning
ended and scored once (2026-12-13: misaki 90.5%, ours 98.6%).
"""

import re
import sys

from misaki import en

SENSES = {
    "read": {"P": "ɹˈid", "D": "ɹˈɛd"},
    "live": {"A": "lˈIv", "V": "lˈɪv"},
    "lives": {"N": "lˈIvz", "V": "lˈɪvz"},
    "record": {"N": "ɹˈɛkəɹd", "V": "ɹəkˈɔɹd"},
    "records": {"N": "ɹˈɛkəɹdz", "V": "ɹəkˈɔɹdz"},
    "recorded": {"N": "ɹˈɛkəɹdᵻd", "V": "ɹəkˈɔɹdᵻd"},
    "present": {"N": "pɹˈɛzᵊnt", "V": "pɹizˈɛnt"},
    "presents": {"N": "pɹˈɛzᵊnts", "V": "pɹizˈɛnts"},
    "object": {"N": "ˈɑbʤəkt", "V": "əbʤˈɛkt"},
    "objects": {"N": "ˈɑbʤəkts", "V": "əbʤˈɛkts"},
    "wind": {"N": "wˈɪnd", "V": "wˈInd"},
    "winds": {"N": "wˈɪndz", "V": "wˈIndz"},
    "tear": {"N": "tˈɪɹ", "V": "tˈɛɹ"},
    "tears": {"N": "tˈɪɹz", "V": "tˈɛɹz"},
    "close": {"S": "klˈOs", "Z": "klˈOz"},
    "closed": {"S": "klˈOst", "Z": "klˈOzd"},
    "use": {"N": "jˈus", "V": "jˈuz"},
    "used": {"Z": "jˈuzd", "T": "jˈust"},
    "minute": {"N": "mˈɪnət", "A": "mInˈut"},
    "wound": {"N": "wˈund", "V": "wˈWnd"},
    "wounds": {"N": "wˈundz", "V": "wˈWndz"},
    "bass": {"F": "bˈæs", "M": "bˈAs"},
    "row": {"L": "ɹˈO", "A": "ɹˈW"},
    "bow": {"O": "bˈO", "W": "bˈW"},
    "lead": {"L": "lˈid", "M": "lˈɛd"},
    "content": {"N": "kˈɑntɛnt", "A": "kəntˈɛnt"},
    "desert": {"N": "dˈɛzəɹt", "V": "dəzˈɜɹt"},
    "refuse": {"V": "ɹəfjˈuz", "N": "ɹˈɛfjˌus"},
    "produce": {"V": "pɹədˈus", "N": "pɹˈOdˌus"},
    "project": {"N": "pɹˈɑʤˌɛkt", "V": "pɹəʤˈɛkt"},
    "projects": {"N": "pɹˈɑʤˌɛkts", "V": "pɹəʤˈɛkts"},
    "permit": {"N": "pˈɜɹmɪt", "V": "pəɹmˈɪt"},
    "house": {"N": "hˈWs", "V": "hˈWz"},
    "excuse": {"V": "ɪkskjˈuz", "N": "ɪkskjˈus"},
    "perfect": {"A": "pˈɜɹfəkt", "V": "pəɹfˈɛkt"},
    "increase": {"V": "ɪnkɹˈis", "N": "ˈɪnkɹˌis"},
    "separate": {"A": "sˈɛpəɹət", "V": "sˈɛpəɹˌAt"},
    "estimate": {"V": "ˈɛstəmˌAt", "N": "ˈɛstəmət"},
    "conduct": {"N": "kˈɑndˌʌkt", "V": "kəndˈʌkt"},
    "contract": {"N": "kˈɑntɹˌækt", "V": "kəntɹˈækt"},
    "subject": {"N": "sˈʌbʤɛkt", "A": "sˈʌbʤɛkt", "V": "səbʤˈɛkt"},
    "dove": {"N": "dˈʌv", "V": "dˈOv"},
    "invalid": {"A": "ɪnvˈælɪd", "N": "ˈɪnvəlɪd"},
    "conflict": {"N": "kˈɑnflˌɪkt", "V": "kənflˈɪkt"},
    "progress": {"N": "pɹˈɑɡɹəs", "V": "pɹəɡɹˈɛs"},
    "suspect": {"N": "sˈʌspˌɛkt", "V": "səspˈɛkt"},
    "survey": {"N": "sˈɜɹvˌA", "V": "səɹvˈA"},
    "abuse": {"V": "əbjˈuz", "N": "əbjˈus"},
    "upset": {"A": "ˌʌpsˈɛt", "N": "ˈʌpsˌɛt"},
    "deliberate": {"A": "dəlˈɪbəɹət", "V": "dəlˈɪbəɹˌAt"},
    "learned": {"A": "lˈɜɹnɪd", "V": "lˈɜɹnd"},
    "graduate": {"N": "ɡɹˈæʤəwət", "V": "ɡɹˈæʤʊˌAt"},
    "moderate": {"A": "mˈɑdəɹət", "V": "mˈɑdəɹˌAt"},
    "alternate": {"A": "ˈɔltəɹnət", "V": "ˈɔltəɹnˌAt"},
    "associate": {"N": "əsˈOsiət", "V": "əsˈOsiˌAt"},
    "attribute": {"N": "ˈætɹəbjˌut", "V": "ətɹˈɪbjˌut"},
    "rebel": {"N": "ɹˈɛbᵊl", "V": "ɹəbˈɛl"},
    "insult": {"N": "ˈɪnsˌʌlt", "V": "ɪnsˈʌlt"},
    "contest": {"N": "kˈɑntˌɛst", "V": "kəntˈɛst"},
    "import": {"N": "ˈɪmpˌɔɹt", "V": "ɪmpˈɔɹt"},
    "convert": {"V": "kənvˈɜɹt", "N": "kˈɑnvˌɜɹt"},
    "reject": {"V": "ɹəʤˈɛkt", "N": "ɹˈiʤˌɛkt"},
    "decrease": {"N": "dˈikɹˌis", "V": "dəkɹˈis"},
}


def lev(a, b):
    row = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        prev, row[0] = row[0], i
        for j, cb in enumerate(b, 1):
            prev, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, prev + (ca != cb))
    return row[-1]


def cases(path):
    for line in open(path, encoding="utf-8"):
        label, sentence = line.rstrip("\n").split("\t")
        word, sense = label.split(":")
        m = re.search(r"\[(\w+)\](\w*)", sentence)
        target = (m.group(1) + m.group(2)).lower()
        yield word, sense, target, sentence.replace("[", "").replace("]", "")


def target_phonemes(g2p, text, target):
    _, tokens = g2p(text)
    for t in tokens:
        if t.text.lower() == target:
            return t.phonemes or ""
    return ""


def judge(word, sense, target, ps):
    senses = SENSES[word]
    if target != word:  # an inflected form: compare the start
        ps_cut = ps[: max(len(v) for v in senses.values())]
    else:
        ps_cut = ps
    best = min(senses, key=lambda s: (lev(ps_cut, senses[s]), s != sense))
    return senses[best] == senses[sense]


def main():
    mode, path, other = sys.argv[1:4]
    g2p = en.G2P(trf=False, british=False)
    data = list(cases(path))
    if mode == "export":
        with open(other, "w", encoding="utf-8") as out:
            for _, _, _, text in data:
                doc = g2p.nlp(text)
                out.write("\t".join(t.text for t in doc) + "\n")
                out.write("\t".join(t.tag_ for t in doc) + "\n")
        return
    ours = [line.rstrip("\n").split("\t") for line in open(other, encoding="utf-8")]
    misaki_right = ours_right = 0
    by_word = {}
    rows = []
    for (word, sense, target, text), tags in zip(data, ours):
        a = target_phonemes(g2p, text, target)
        orig = g2p.nlp
        def patched(t, orig=orig, tags=tags):
            doc = orig(t)
            assert len(doc) == len(tags), (t, len(doc), len(tags))
            for tok, tag in zip(doc, tags):
                tok.tag_ = tag
            return doc
        g2p.nlp = patched
        b = target_phonemes(g2p, text, target)
        g2p.nlp = orig
        ra, rb = judge(word, sense, target, a), judge(word, sense, target, b)
        misaki_right += ra
        ours_right += rb
        w = by_word.setdefault(word, [0, 0, 0])
        w[0] += 1
        w[1] += ra
        w[2] += rb
        if not (ra and rb):
            rows.append(f"{'ok ' if ra else 'BAD'} {'ok ' if rb else 'BAD'} {word}:{sense} {a} {b} | {text}")
    n = len(data)
    print(f"misaki {misaki_right}/{n} = {100 * misaki_right / n:.1f}%")
    print(f"ours   {ours_right}/{n} = {100 * ours_right / n:.1f}%")
    print("per word (n, misaki, ours):")
    print(" ".join(f"{w}:{v[0]}/{v[1]}/{v[2]}" for w, v in sorted(by_word.items())))
    print("misaki ours word:sense misaki_ps ours_ps | sentence")
    print("\n".join(rows))


main()
