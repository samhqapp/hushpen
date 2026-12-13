"""Builds the tagger training corpus: public-domain Project Gutenberg books tagged by spaCy
en_core_web_sm (MIT), the tagger misaki uses. Output: one `word\tTAG` per line, a blank line
between sentences, spaCy's tokens as they are (`do`, `n't`), as Hushpen's misaki port cuts them.

Usage, in a venv with spacy 3.8 and en_core_web_sm 3.8.0: python make_corpus.py OUT_DIR
The 2026-12-13 model used the books below: 9,433,705 tokens in OUT_DIR/corpus.tsv.
"""

import os
import re
import sys
import urllib.request

import spacy

BOOKS = """
1342 84 11 1661 98 74 76 345 174 2554 1400 46 1260 768 158 161 205 215 910 120 43 36 35 5230
64317 2814 1952 25344 514 2591 1232 5200 829 2009 10007 41 55 16 113 45 2852 244 3825 844
20203 33283 408 23 2097 147 1250 61 5827 7849 2680 28054 2542 543 1156 541 233 140 242 24 160
86 245 209 219 805 236 2226 421 62 78 1695 130 159 863 1155 558 308 8164 2776 4217 8492
1184 2600
""".split()

out_dir = sys.argv[1]
ids = sys.argv[2:] or BOOKS
os.makedirs(f"{out_dir}/books", exist_ok=True)


def book(gid):
    path = f"{out_dir}/books/{gid}.txt"
    if not os.path.exists(path):
        url = f"https://www.gutenberg.org/cache/epub/{gid}/pg{gid}.txt"
        req = urllib.request.Request(url, headers={"User-Agent": "corpus-builder"})
        with urllib.request.urlopen(req, timeout=60) as r, open(path, "wb") as f:
            f.write(r.read())
    text = open(path, encoding="utf-8", errors="ignore").read()
    start = re.search(r"\*\*\* ?START OF.*?\*\*\*", text)
    end = re.search(r"\*\*\* ?END OF", text)
    text = text[start.end() if start else 0 : end.start() if end else len(text)]
    for para in re.split(r"\n\s*\n", text):
        para = " ".join(para.split()).replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"')
        para = para.replace("_", "")
        if len(para) > 40 and sum(c.isalpha() for c in para) > 0.6 * len(para):
            yield para


nlp = spacy.load("en_core_web_sm", disable=["parser", "ner", "lemmatizer"])
nlp.enable_pipe("senter")


def paras():
    for gid in ids:
        try:
            yield from book(gid)
        except Exception as e:  # a missing book is skipped
            print(f"skip {gid}: {e}", file=sys.stderr)


n = 0
with open(f"{out_dir}/corpus.tsv", "w") as out:
    for doc in nlp.pipe(paras(), batch_size=256, n_process=4):
        for sent in doc.sents:
            words = [(t.text, t.tag_) for t in sent if not t.is_space]
            if len(words) < 3:
                continue
            out.write("".join(f"{w}\t{tag}\n" for w, tag in words) + "\n")
            n += len(words)
print("tokens", n)
