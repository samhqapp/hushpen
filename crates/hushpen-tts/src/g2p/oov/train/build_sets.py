"""Builds train.tsv (word, phonemes) and test.tsv (word, source, cmu_ref, hand_ref).

Test words are absent from the Kokoro lexicon, cannot be read with the worker's -s/-ed/-ing
rules, and are kept out of the training data. G2P_DIR holds the inputs: lexicon-us-en.txt
(Kokoro's), cmudict.dict, propernames and words (/usr/share/dict), hand.tsv, and misaki's
data folder (MISAKI_DATA, us_gold.json and us_silver.json).
"""
import json, os, random, re, unicodedata
from arpa import load_cmu, to_misaki

D = os.environ.get('G2P_DIR', './')
M = os.environ.get('MISAKI_DATA', D + 'venv/lib/python3.12/site-packages/misaki/data/')
rng = random.Random(7)
OK = re.compile(r"^[a-z][a-z'-]*[a-z]$")


def fold(w):
    return unicodedata.normalize('NFKD', w).encode('ascii', 'ignore').decode().lower()


lex = {}
for line in open(D + 'lexicon-us-en.txt'):
    f = line.split()
    lex[f[0]] = ''.join(f[1:])


def derivable(w):
    for suf in ("'s", 's', 'es', 'ed', 'd', 'ing', 'ies', 'ied'):
        if w.endswith(suf) and len(w) - len(suf) >= 3:
            stem = w[: -len(suf)]
            if stem in lex or stem + 'e' in lex or stem + 'y' in lex or (len(stem) > 3 and stem[-1] == stem[-2] and stem[:-1] in lex):
                return True
    return False


def oov(w):
    f = fold(w)
    return bool(OK.match(f)) and f not in lex and not derivable(f)


cmu = load_cmu(D + 'cmudict.dict')
test, seen = [], set()


def add(word, source, n=None, hand=''):
    f = fold(word)
    if f in seen or not oov(word):
        return False
    seen.add(f)
    ref = to_misaki(cmu[f]) if f in cmu else ''
    test.append((word, source, ref, hand))
    return True


for line in open(D + 'hand.tsv'):
    parts = line.rstrip('\n').split('\t')
    add(parts[0], 'hand-' + parts[1], hand=parts[2] if len(parts) > 2 else '')
names = [l.strip() for l in open(D + 'propernames.txt')]
rng.shuffle(names)
n = 0
for w in names:
    n += add(w, 'propername')
    if n >= 400:
        break
cmu_oov = sorted(w for w in cmu if oov(w) and "'" not in w)
rng.shuffle(cmu_oov)
n = 0
for w in cmu_oov:
    n += add(w.capitalize() if True else w, 'cmu')
    if n >= 500:
        break
words = [l.strip() for l in open(D + 'dict-words.txt')]
rare = [w for w in words if w.islower() and fold(w) not in cmu and len(w) >= 5]
rng.shuffle(rare)
n = 0
for w in rare:
    n += add(w, 'rare')
    if n >= 500:
        break
common = [w for w in lex if w.isalpha() and 5 <= len(w) <= 10]
rng.shuffle(common)
n = 0
for w in common:
    i = rng.randrange(1, len(w) - 1)
    kind = rng.randrange(3)
    if kind == 0:
        t = w[:i] + w[i + 1] + w[i] + w[i + 2:]
    elif kind == 1:
        t = w[:i] + w[i + 1:]
    else:
        t = w[:i] + w[i] + w[i:]
    if fold(t) not in cmu:
        n += add(t, 'typo')
    if n >= 2000 - len(test) and len(test) >= 2000:
        break
    if len(test) >= 2000:
        break

with open(D + 'test.tsv', 'w') as out:
    for row in test:
        out.write('\t'.join(row) + '\n')
print('test', len(test), {s: sum(r[1] == s for r in test) for s in sorted({r[1] for r in test})})
print('hand refs', sum(bool(r[3]) for r in test), 'cmu refs', sum(bool(r[2]) for r in test))

# Training data: misaki gold and silver (lowercase keys; a lowercase entry wins), then CMUdict
# words the lexicon lacks, mapped to misaki phonemes. Test words stay out.
train = {}
for name in ('us_silver.json', 'us_gold.json'):
    data = json.load(open(M + name))
    for k, v in sorted(data.items(), key=lambda kv: kv[0].islower()):
        if isinstance(v, dict):
            v = v.get('DEFAULT')
        f = fold(k)
        if v and OK.match(f) and f not in seen:
            train[f] = v
cmu_added = 0
for w, p in cmu.items():
    if w not in train and OK.match(w) and w not in seen:
        train[w] = to_misaki(p)
        cmu_added += 1
with open(D + 'train.tsv', 'w') as out:
    for w, p in train.items():
        out.write(f'{w}\t{p}\n')
print('train', len(train), 'from cmu', cmu_added)
