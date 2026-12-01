"""Rewrites palm_detection.onnx so ONNX Runtime's CoreML provider can run nearly all of it.

The OpenCV Zoo export has two quirks CoreML (NeuralNetwork format) rejects, which split the graph
into 30 CoreML/CPU pieces and make it no faster than the CPU:
  - PRelu slopes shaped [1, C, 1, 1]; CoreML wants [C, 1, 1]. Same broadcast on a 4-D input.
  - Constant-mode Pad without an explicit constant_value; we add 0.0, the default.
Both rewrites leave the model's math unchanged; the script checks that the outputs still match on
the CPU. The two bilinear Resize ops (half_pixel) stay on the CPU.

Usage (needs `pip install onnx onnxruntime numpy`):
  python tools/patch_palm_for_coreml.py models/palm_detection.onnx models/palm_detection_coreml.onnx
"""
import sys

import numpy as np
import onnx
from onnx import helper, numpy_helper

src, dst = sys.argv[1], sys.argv[2]
model = onnx.load(src)
g = model.graph
inits = {i.name: i for i in g.initializer}

prelu = pad = 0
for node in g.node:
    if node.op_type == "PRelu":
        slope = inits[node.input[1]]
        if len(slope.dims) == 4 and slope.dims[0] == 1:
            arr = numpy_helper.to_array(slope).reshape(slope.dims[1:])
            slope.CopyFrom(numpy_helper.from_array(arr, slope.name))
            prelu += 1
    elif node.op_type == "Pad" and len(node.input) == 2:
        name = node.name + "_zero"
        g.initializer.append(numpy_helper.from_array(np.array(0.0, dtype=np.float32), name))
        node.input.append(name)
        pad += 1

onnx.checker.check_model(model)
onnx.save(model, dst)
print(f"patched {prelu} PRelu slopes and {pad} Pads → {dst}")

try:
    import onnxruntime as ort
except ImportError:
    sys.exit("onnxruntime not installed; outputs not compared")
x = np.random.default_rng(0).random((1, 192, 192, 3), dtype=np.float32)
a = ort.InferenceSession(src, providers=["CPUExecutionProvider"]).run(None, {"input_1": x})
b = ort.InferenceSession(dst, providers=["CPUExecutionProvider"]).run(None, {"input_1": x})
diff = max(float(np.abs(p - q).max()) for p, q in zip(a, b))
print(f"max output difference: {diff:g}")
assert diff < 1e-4
