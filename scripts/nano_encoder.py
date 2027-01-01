"""Build the optional Nano encoder with outputs for Hushpen's word times.

Input is the multifunction encoder.mlpackage exported by cohere-metal
f48edd5f476d1e65d2cb652f2f1a6458dce51aec from the Nano q8 bundle.
Run with coremltools on a Mac. The input package is never changed.
"""
import argparse
import json
import math
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import tempfile
import zlib

from coremltools.proto import Model_pb2


def expose_layers(model):
    """Keep the last of four residual additions in blocks 8 and 18."""
    functions = {f.name: f for f in model.description.functions}
    if set(functions) != {f"b{n}" for n in range(512, 3585, 512)}:
        raise ValueError("Expected all seven Nano input lengths")
    for name, desc in functions.items():
        block, = model.mlProgram.functions[name].block_specializations.values()
        rows = int(name[1:]) // 8
        shape = [1, 768, 1, rows]
        residuals = [
            out.name
            for op in block.operations if op.type == "add"
            for out in op.outputs
            if [d.constant.size for d in out.type.tensorType.dimensions] == shape
        ]
        if len(residuals) != 96 or list(block.outputs) != ["enc"]:
            raise ValueError(f"Unexpected Nano graph for {name}")
        for layer, expected in [(8, "x_379_cast_fp16"), (18, "x_779_cast_fp16")]:
            result = residuals[4 * layer + 3]
            if result != expected:
                raise ValueError(f"Unexpected encoder output {result} for {name}")
            block.outputs.append(result)
            output = desc.output.add()
            output.name = result
            output.type.multiArrayType.dataType = desc.output[0].type.multiArrayType.dataType
            output.type.multiArrayType.shape.extend(shape)


def tensors():
    """Graph order, row slice, and multiplier for the scaled residual stream."""
    for layer in ("conv0", "dw1", "pw1", "dw2", "pw2", "out"):
        for suffix in ("w", "b"):
            yield f"sub.{layer}.{suffix}", 0, 8 if layer == "out" else 1
    for i in range(24):
        prefix = f"enc.{i}."
        for n in (1, 2):
            yield prefix + f"norm_feed_forward{n}", 0, 1
            for role, start, factor in (("gu", 0, 1), ("gu", 2304, 1), ("down", 0, 4)):
                for suffix in ("w", "b"):
                    yield prefix + f"ff{n}.{role}.{suffix}", start, factor
            if n == 1:
                yield prefix + "norm_self_att", 0, 1
                yield prefix + "attn.qkv.w", 0, 1
                yield prefix + "attn.qn", 0, 1 / math.sqrt(96)
                yield prefix + "attn.kn", 0, 1
                for role, factor in (("attn.o", 8), ("conv.pw1", 1), ("conv.dw", 1), ("conv.pw2", 8)):
                    if role == "conv.pw1":
                        yield prefix + "norm_conv", 0, 1
                    for suffix in ("w", "b"):
                        yield prefix + role + "." + suffix, 0, factor
    yield "enc.out_norm", 0, 1


def template(bundle, destination):
    """Keep only the program, position tables and blob headers. No trained weights."""
    files = {p.relative_to(bundle).as_posix(): p.read_bytes()
             for p in bundle.rglob("*") if p.is_file() and p.name != "weight.bin"}
    index = json.loads(Path("vendor/cohere_metal/index.json").read_text())["tensors"]
    constants, layout = {}, {}
    with (bundle / "weights/weight.bin").open("rb") as weights:
        constants[0] = weights.read(64)
        for function in files["model.mil"].decode().split("    func ")[1:]:
            names = iter(tensors())
            for line in function.splitlines():
                offsets = [int(n) for n in re.findall(r"offset = uint64\((\d+)\)", line)]
                if not offsets:
                    continue
                position = re.search(r" (var_(26|71|136|201)|cos|sin)_to_fp16", line)
                sizes = []
                for offset in offsets:
                    weights.seek(offset)
                    header = weights.read(64)
                    magic, _, size, start = struct.unpack_from("<IIQQ", header)
                    if magic != 0xDEADBEEF or start != offset + 64:
                        raise ValueError("Unexpected blob header")
                    sizes.append(size)
                    constants[offset] = header + (weights.read(size) if position else b"")
                if position:
                    continue
                name, row, factor = next(names)
                shape = index[name]["shape"]
                width = math.prod(shape[1:])
                rows = shape[0] // (2 if ".gu." in name else 1)
                quant = len(offsets) == 2
                if sizes != ([rows * width, rows * 2] if quant else [rows * width * 2]):
                    raise ValueError(f"Unexpected shape for {name}: {sizes}")
                item = dict(name=name, row=row, factor=factor, rows=rows, width=width,
                            start=offsets[0]+64, scales=offsets[1]+64 if quant else 0)
                if layout.setdefault(offsets[0], item) != item:
                    raise ValueError("Inconsistent shared weight")
            if next(names, None):
                raise ValueError("Incomplete graph")
    data = dict(files=files, constants={str(k): v for k, v in constants.items()},
                layout=list(layout.values()))
    destination.write_bytes(zlib.compress(plistlib.dumps(data, fmt=plistlib.FMT_BINARY), 9, wbits=-15))


def build(source, destination):
    with tempfile.TemporaryDirectory(dir=destination) as work:
        package = Path(work) / "cohere_transcribe_2_nano.mlpackage"
        path = Path("Data/com.apple.CoreML/model.mlmodel")
        model = Model_pb2.Model()
        model.ParseFromString((source / path).read_bytes())
        expose_layers(model)
        shutil.copytree(source, package, ignore=shutil.ignore_patterns("model.mlmodel"))
        (package / path).write_bytes(model.SerializeToString())
        subprocess.run(["xcrun", "coremlcompiler", "compile", package, work], check=True)
        template(package.with_suffix(".mlmodelc"), destination / "nano_graph.bin")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    build(args.source, args.destination)
