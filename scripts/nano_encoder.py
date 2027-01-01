"""Build the optional Nano encoder with outputs for Hushpen's word times.

Input is the multifunction encoder.mlpackage exported by cohere-metal
f48edd5f476d1e65d2cb652f2f1a6458dce51aec from the Nano q8 bundle.
Run with coremltools on a Mac. The input package is never changed.
"""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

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


def build(source, destination):
    with tempfile.TemporaryDirectory(dir=destination) as work:
        package = Path(work) / "cohere_transcribe_2_nano.mlpackage"
        path = Path("Data/com.apple.CoreML/model.mlmodel")
        model = Model_pb2.Model()
        model.ParseFromString((source / path).read_bytes())
        expose_layers(model)
        shutil.copytree(source, package, ignore=shutil.ignore_patterns("model.mlmodel"))
        (package / path).write_bytes(model.SerializeToString())
        subprocess.run(["xcrun", "coremlcompiler", "compile", package, destination], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    build(args.source, args.destination)
