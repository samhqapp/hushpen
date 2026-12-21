"""Exports <dir>/best.pt to g2p.onnx (fp32) and g2p.int8.onnx, then writes out/ours_fp32.tsv and
out/ours_int8.tsv (word, phonemes, ms) from onnxruntime on CPU with one thread.

python export.py <dir> <d_model> <layers>
"""
import os, sys, time
import numpy as np, torch
import onnxruntime as ort
from onnxruntime.quantization import quantize_dynamic, QuantType
import train

out, d, layers = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
model = train.G2P(d, layers)
model.load_state_dict(torch.load(out + '/best.pt', map_location='cpu'))
model.eval()
fp32, int8 = out + '/g2p.onnx', out + '/g2p.int8.onnx'
# The TorchScript exporter bakes the example length into attention reshapes; dynamo keeps n symbolic.
n = torch.export.Dim('n', min=1, max=train.MAX_CHARS)
torch.onnx.export(train.Export(model), (torch.tensor([train.encode('hushpen')]),), fp32, input_names=['chars'],
                  output_names=['phonemes'], dynamic_shapes={'chars': {1: n}}, opset_version=18,
                  dynamo=True, external_data=False)
quantize_dynamic(fp32, int8, weight_type=QuantType.QInt8)
print('sizes', os.path.getsize(fp32), os.path.getsize(int8))

words = [l.split('\t')[0] for l in open(train.D + 'test.tsv')]
for name, path in (('ours_fp32', fp32), ('ours_int8', int8)):
    opt = ort.SessionOptions(); opt.intra_op_num_threads = 1
    s = ort.InferenceSession(path, opt, providers=['CPUExecutionProvider'])
    rows = []
    for w in words:
        t = time.perf_counter()
        ids = [train.CHARS.find(c) for c in w.lower()]
        p = '' if min(ids) < 0 or len(ids) > train.MAX_CHARS else train.collapse(
            s.run(None, {'chars': np.array([ids], dtype=np.int64)})[0][0].tolist())
        rows.append((w, p.replace('ɾ', 'T').replace('ʔ', 't'), (time.perf_counter() - t) * 1000))
    with open(train.D + f'out/{name}.tsv', 'w') as f:
        f.writelines(f'{w}\t{p}\t{ms:.3f}\n' for w, p, ms in rows)
    print(name, 'median ms', sorted(r[2] for r in rows)[len(rows) // 2])
