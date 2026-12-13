"""Scores out/<candidate>.tsv against the references in test.tsv.

PER = phoneme edit distance / reference length (stress marks count as symbols; 'flat' drops them).
"""
import os, statistics, sys

D = os.environ.get('G2P_DIR', os.path.dirname(os.path.abspath(__file__)) + '/')
KEEP = set('AIOWYbdfhijklmnpstuvwzæðŋɑɔəɛɜɡɪɹʃʊʌʒʤʧˈˌθᵊᵻT')


def norm(s):
    s = s.replace('ɾ', 'T').replace('ʔ', 't').replace('g', 'ɡ')
    return ''.join(c for c in s if c in KEEP)


def edit(a, b):
    d = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        prev, d[0] = d[0], i
        for j, cb in enumerate(b, 1):
            prev, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, prev + (ca != cb))
    return d[-1]


test = [l.rstrip('\n').split('\t') for l in open(D + 'test.tsv')]
espeak = {l.split('\t')[0]: norm(l.split('\t')[1]) for l in open(D + 'out/espeak.tsv')}


def score(pred, ref_of, subset=None):
    errs = flat = total = ftotal = right = n = 0
    for row in test:
        w = row[0]
        ref = ref_of(row)
        if not ref or (subset and not subset(row)):
            continue
        p = pred.get(w, '')
        errs += edit(p, ref); total += len(ref)
        fp, fr = p.replace('ˈ', '').replace('ˌ', ''), ref.replace('ˈ', '').replace('ˌ', '')
        flat += edit(fp, fr); ftotal += len(fr)
        right += p == ref; n += 1
    return errs / total * 100, flat / ftotal * 100, right / n * 100, n


refs = {
    'espeak (2000)': lambda r: espeak.get(r[0]),
    'hand (100)': lambda r: norm(r[3]),
    'cmu (888)': lambda r: norm(r[2]),
}
names = sys.argv[1:] or sorted(f[:-4] for f in os.listdir(D + 'out') if f.endswith('.tsv'))
print(f"{'candidate':12}" + ''.join(f'{k:>32}' for k in refs) + '   ms/word')
print(f"{'':12}" + ''.join(f'{"PER  flatPER  word%":>32}' for _ in refs))
for name in names:
    rows = [l.rstrip('\n').split('\t') for l in open(D + f'out/{name}.tsv')]
    pred = {r[0]: norm(r[1]) for r in rows}
    ms = statistics.median(float(r[2]) for r in rows) if rows and len(rows[0]) > 2 else 0
    cells = ''
    for k, ref in refs.items():
        per, flat, acc, n = score(pred, ref)
        cells += f'{per:>14.1f}{flat:>9.1f}{acc:>9.1f}'
    print(f'{name:12}{cells}{ms:>10.2f}')
