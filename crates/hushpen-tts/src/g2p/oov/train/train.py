"""Small CTC transformer G2P: letters in, misaki phonemes out, one forward pass per word.

python train.py <out_dir> <d_model> <layers> <epochs> [bench]
"""
import math, os, random, sys, time
import torch, torch.nn as nn, torch.nn.functional as F

D = os.environ.get('G2P_DIR', './')
DEV = 'mps' if torch.backends.mps.is_available() else 'cpu'
CHARS = "_'-abcdefghijklmnopqrstuvwxyz"          # index 0 pads
PHONES = '_AIOWYbdfhijklmnpstuvwzæðŋɑɔəɛɜɡɪɹɾʃʊʌʒʔʤʧˈˌθᵊᵻ'  # index 0 is the CTC blank
REPEAT = 3
MAX_CHARS = 32
torch.set_num_threads(4)


class G2P(nn.Module):
    def __init__(self, d, layers, heads=4):
        super().__init__()
        self.emb = nn.Embedding(len(CHARS), d, padding_idx=0)
        self.pos = nn.Embedding(MAX_CHARS * REPEAT, d)
        layer = nn.TransformerEncoderLayer(d, heads, 4 * d, dropout=0.1, batch_first=True, norm_first=True)
        self.enc = nn.TransformerEncoder(layer, layers, enable_nested_tensor=False)
        self.norm = nn.LayerNorm(d)
        self.out = nn.Linear(d, len(PHONES))

    def forward(self, chars, pad_mask=None):
        x = chars.repeat_interleave(REPEAT, dim=1)
        pos = torch.arange(x.shape[1], device=x.device).unsqueeze(0)
        h = self.emb(x) + self.pos(pos)
        if pad_mask is not None:
            pad_mask = pad_mask.repeat_interleave(REPEAT, dim=1)
        h = self.enc(h, src_key_padding_mask=pad_mask)
        return self.out(self.norm(h))


class Export(nn.Module):
    """chars [1, n] int64 -> phoneme ids [1, 3n] int64 (argmax; the caller collapses CTC)."""

    def __init__(self, m):
        super().__init__()
        self.m = m

    def forward(self, chars):
        return self.m(chars).argmax(-1)


def encode(word):
    return [CHARS.index(c) for c in word]


def collapse(ids):
    out, prev = [], 0
    for i in ids:
        if i != prev and i != 0:
            out.append(PHONES[i])
        prev = i
    return ''.join(out)


def load():
    rows = []
    for line in open(D + 'train.tsv'):
        w, p = line.rstrip('\n').split('\t')
        if len(w) > MAX_CHARS or any(c not in PHONES[1:] for c in p) or len(p) > REPEAT * len(w) - 1:
            continue
        rows.append((encode(w), [PHONES.index(c) for c in p], w, p))
    return rows


def batches(rows, size, shuffle):
    rows = sorted(rows, key=lambda r: len(r[0]))
    chunks = [rows[i:i + size] for i in range(0, len(rows), size)]
    if shuffle:
        random.shuffle(chunks)
    for chunk in chunks:
        n = max(len(r[0]) for r in chunk)
        x = torch.zeros(len(chunk), n, dtype=torch.long)
        for i, r in enumerate(chunk):
            x[i, :len(r[0])] = torch.tensor(r[0])
        tgt = torch.cat([torch.tensor(r[1]) for r in chunk])
        yield x, x == 0, torch.tensor([REPEAT * len(r[0]) for r in chunk]), tgt, torch.tensor([len(r[1]) for r in chunk]), chunk


def edit(a, b):
    d = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        prev, d[0] = d[0], i
        for j, cb in enumerate(b, 1):
            prev, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, prev + (ca != cb))
    return d[-1]


def evaluate(model, rows):
    model.eval()
    errs = total = right = 0
    with torch.no_grad():
        for x, mask, il, _, _, chunk in batches(rows, 512, False):
            ids = model(x.to(DEV), mask.to(DEV)).argmax(-1).cpu()
            for i, r in enumerate(chunk):
                got = collapse(ids[i, :il[i]].tolist())
                errs += edit(got, r[3]); total += len(r[3]); right += got == r[3]
    model.train()
    return errs / total, right / len(rows)


def main():
    out, d, layers, epochs = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
    bench = len(sys.argv) > 5
    random.seed(0); torch.manual_seed(0)
    rows = load()
    random.shuffle(rows)
    val, train = rows[:3000], rows[3000:]
    model = G2P(d, layers)
    if os.environ.get('INIT'):  # continue from a checkpoint with a fresh, shorter schedule
        model.load_state_dict(torch.load(os.environ['INIT'], map_location='cpu'))
    model = model.to(DEV)
    print('params', sum(p.numel() for p in model.parameters()), 'train', len(train), flush=True)
    bs, lr = int(os.environ.get('BS', 128)), float(os.environ.get('LR', 1e-3))
    opt = torch.optim.AdamW(model.parameters(), lr=lr, weight_decay=0.01)
    steps = epochs * math.ceil(len(train) / bs)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, max_lr=lr, total_steps=steps, pct_start=0.05)
    best = 9
    for epoch in range(epochs):
        t0, loss_sum, n = time.time(), 0.0, 0
        for x, mask, il, tgt, tl, _ in batches(train, bs, True):
            logp = F.log_softmax(model(x.to(DEV), mask.to(DEV)), -1).transpose(0, 1).float().cpu()
            loss = F.ctc_loss(logp, tgt, il, tl, zero_infinity=True)
            opt.zero_grad(); loss.backward()
            nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step(); sched.step()
            loss_sum += loss.item(); n += 1
            if bench and n == 50:
                print(f'{(time.time() - t0) / 50 * len(train) / bs / 60:.1f} min per epoch'); return
        per, acc = evaluate(model, val)
        print(f'epoch {epoch} loss {loss_sum / n:.3f} val PER {per:.4f} word acc {acc:.4f} {time.time() - t0:.0f}s', flush=True)
        if per < best:
            best = per
            torch.save(model.state_dict(), out + '/best.pt')
    model = model.cpu()
    model.load_state_dict(torch.load(out + '/best.pt', map_location='cpu'))
    model.eval()
    torch.onnx.export(Export(model), torch.tensor([encode('hushpen')]), out + '/g2p.onnx', input_names=['chars'],
                      output_names=['phonemes'], dynamic_axes={'chars': {1: 'n'}, 'phonemes': {1: 'm'}},
                      opset_version=17, dynamo=False)
    print('exported', flush=True)


if __name__ == '__main__':
    main()
