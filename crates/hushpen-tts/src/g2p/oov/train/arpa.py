"""ARPAbet (CMUdict) to misaki US phonemes, checked against misaki's gold lexicon."""
import json, sys

V = {'AA': 'ɑ', 'AE': 'æ', 'AH': 'ʌ', 'AO': 'ɔ', 'AW': 'W', 'AY': 'I', 'EH': 'ɛ', 'ER': 'ɜɹ',
     'EY': 'A', 'IH': 'ɪ', 'IY': 'i', 'OW': 'O', 'OY': 'Y', 'UH': 'ʊ', 'UW': 'u'}
C = {'B': 'b', 'CH': 'ʧ', 'D': 'd', 'DH': 'ð', 'F': 'f', 'G': 'ɡ', 'HH': 'h', 'JH': 'ʤ', 'K': 'k',
     'L': 'l', 'M': 'm', 'N': 'n', 'NG': 'ŋ', 'P': 'p', 'R': 'ɹ', 'S': 's', 'SH': 'ʃ', 'T': 't',
     'TH': 'θ', 'V': 'v', 'W': 'w', 'Y': 'j', 'Z': 'z', 'ZH': 'ʒ'}


def to_misaki(arpa):
    out = []  # list of (phoneme string, is_vowel, stress)
    for i, p in enumerate(arpa):
        base, stress = (p[:-1], int(p[-1])) if p[-1].isdigit() else (p, None)
        if base in V:
            v = V[base]
            if stress == 0:
                v = {'AH': 'ə', 'ER': 'əɹ'}.get(base, v)
            out.append([v, True, stress])
        else:
            out.append([C[base], False, None])
    # flap: t after a vowel (or ɹ after a vowel) and before an unstressed vowel
    for i in range(1, len(out) - 1):
        ph, isv, _ = out[i]
        if ph != 't':
            continue
        prev, nxt = out[i - 1], out[i + 1]
        prev_vowel = prev[1] or (prev[0] == 'ɹ' and i >= 2 and out[i - 2][1])
        if prev_vowel and nxt[1] and nxt[2] == 0:
            out[i][0] = 'ɾ'
    # syllabic l after a consonant at the end: -kəl -> -kᵊl
    if len(out) >= 3 and out[-1][0] == 'l' and out[-2][0] == 'ə' and not out[-3][1]:
        out[-2][0] = 'ᵊ'
    s = ''
    for ph, isv, stress in out:
        if isv and stress == 1:
            s += 'ˈ'
        elif isv and stress == 2:
            s += 'ˌ'
        s += ph
    return s


def load_cmu(path):
    cmu = {}
    for line in open(path):
        w, *p = line.split('#')[0].split()
        if '(' in w:
            continue
        cmu[w] = p
    return cmu


if __name__ == '__main__':
    import os
    D = os.environ.get('G2P_DIR', './')
    M = os.environ.get('MISAKI_DATA', D + 'venv/lib/python3.12/site-packages/misaki/data/')
    gold = json.load(open(M + 'us_gold.json'))
    gold = {k.lower(): (v if isinstance(v, str) else v.get('DEFAULT')) for k, v in gold.items()}
    cmu = load_cmu(D + 'cmudict.dict')
    both = [w for w in cmu if w in gold and gold[w]]
    same = sum(to_misaki(cmu[w]) == gold[w] for w in both)
    print(f'exact agreement {same}/{len(both)} = {same/len(both):.3f}')
    bad = [(w, to_misaki(cmu[w]), gold[w]) for w in both if to_misaki(cmu[w]) != gold[w]]
    for b in bad[:: max(1, len(bad) // 40)]:
        print(*b)
