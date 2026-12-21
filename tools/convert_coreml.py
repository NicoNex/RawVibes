#!/usr/bin/env python3
"""An ONNX network as a Core ML program, for iPadOS, which has no ONNX Runtime, and for Macs, where it is faster.

Writes 0.mil and 0.bin (a compiled model less its weights) and 0.json: where in the file the app downloads anyway each
weight is (byte offset, then [count, byte stride] an axis, 16 bits at a time), as tools/convert_sam3_coreml.py does for
SAM 3's encoder (core/src/coreml.rs: raise its VERSION after a change). The weights stay 32-bit, as in the file, and
the program runs on the GPU; with --half they are made 16-bit as the app assembles them, and it runs on the Neural Engine.

Usage: convert_coreml.py <graph.onnx> <weights file> <out dir> [--half]   (models/coreml/<the weights file's name less its extension>)
  models/deblur/nafnet.onnx  <models>/nafnet.safetensors   models/coreml/nafnet  --half
  models/deblur/lakdnet.onnx <models>/lakdnet.pth          models/coreml/lakdnet --half
  <models>/sam3-decoder.onnx <models>/sam3-decoder.onnx    models/coreml/sam3-decoder
<models> is where the app downloads them (~/.local/share/rawvibes/models).
Needs: macOS, Python 3.11, coremltools 9, torch 2.7, onnx2torch, onnxsim, onnx, numpy.
"""

import json
import re
import struct
import sys
import tempfile
from pathlib import Path

import coremltools as ct
import numpy as np
import onnx
import onnxsim
import torch
from onnx import numpy_helper
from onnx2torch import convert
from onnx2torch.node_converters.registry import add_converter
from onnx2torch.utils.common import OperationConverterResult, onnx_mapping_from_node


class ScatterElements(torch.nn.Module):
    """What SAM 3's decoder needs of it, which onnx2torch lacks: no reduction."""

    def __init__(self, axis):
        super().__init__()
        self.axis = axis

    def forward(self, data, indices, updates):
        return torch.scatter(data, self.axis, indices, updates)


@add_converter(operation_type="ScatterElements", version=16)
def _(node, graph):
    assert node.attributes.get("reduction", "none") == "none"
    module = ScatterElements(node.attributes.get("axis", 0))
    return OperationConverterResult(torch_module=module, onnx_mapping=onnx_mapping_from_node(node=node))


# What may be folded into a constant: what is larger is computed, its weights read from the file.
SMALL = "64KB"
graph, source, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
assert sys.argv[4:] in ([], ["--half"]), __doc__
half = sys.argv[4:] == ["--half"]
file = source.read_bytes()
model = onnx.load(graph, load_external_data=False)
external = any(t.external_data for t in model.graph.initializer)
if external:
    onnx.load_external_data_for_model(model, str(source.parent))

# SAM 3's decoder: the inputs segment.rs always gives the same (three tokens of text, no example boxes) become
# constants, and what only they fed folds away; the boxes go too.
FIXED = {
    "language_padding": np.array([[0.0] * 3 + [1.0] * 29], np.float32),
    "exemplar_boxes": np.zeros((8, 1, 4), np.float32),
    "exemplar_labels": np.zeros((8, 1), np.int64),
    "exemplar_mask": np.ones((1, 8), np.float32),
}
DROPPED = {"pred_boxes"}
g = model.graph
for i in [i for i in g.input if i.name in FIXED]:
    g.input.remove(i)
    g.initializer.append(numpy_helper.from_array(FIXED[i.name], i.name))
for o in [o for o in g.output if o.name in DROPPED]:
    g.output.remove(o)
# Large values the weights alone make (the first layer's queries and where they look): Core ML would compute them
# once, into constants that are in no file. Made from an input that is always 0, they are computed each time.
def anchored(model):
    g = model.graph
    made = {o: n for n in g.node for o in n.output}
    known = {i.name for i in g.initializer} | {""}
    infer = onnx.shape_inference.infer_shapes(model).graph.value_info
    info = {v.name: v.type.tensor_type for v in infer}
    fixed = {}

    def constant(t):
        if t not in fixed:
            # Shapes are fixed here.
            n = made.get(t)
            fixed[t] = t in known or (n is not None and (n.op_type == "Shape" or all(constant(i) for i in n.input)))
        return fixed[t]

    def large(t):
        # Of a size not known yet (a Reshape the weights compute): perhaps.
        dims = [d.dim_value for d in info[t].shape.dim] if t in info else []
        return t in info and info[t].elem_type == 1 and (0 in dims or 4 * np.prod(dims) > 65536)

    roots = set()

    def walk(t):
        n = made.get(t)
        if n is None or n.op_type == "Constant" or not constant(t):
            return
        # What computes its values; not what computes its shape.
        inner = [i for i in n.input if i in made and made[i].op_type != "Constant" and i in info and info[i].elem_type == 1]
        if not inner and info.get(t) and info[t].elem_type == 1:
            roots.add(t)
        for i in inner:
            walk(i)

    for t in [o for n in g.node for o in n.output if large(o) and constant(o)]:
        walk(t)
    if not roots:
        return
    g.input.append(onnx.helper.make_tensor_value_info("zero", onnx.TensorProto.FLOAT, [1]))
    for r in roots:
        for n in g.node:
            for k, i in enumerate(n.input):
                if i == r:
                    n.input[k] = r + "+0"
        g.node.append(onnx.helper.make_node("Add", [r, "zero"], [r + "+0"]))
    model.graph.CopyFrom(onnx.helper.make_graph(toposorted(g), g.name, g.input, g.output, g.initializer))
    onnx.checker.check_model(model)


def toposorted(g):
    ready = {i.name for i in g.input} | {i.name for i in g.initializer} | {""}
    left, out = list(g.node), []
    while left:
        later = []
        for n in left:
            (out if all(i in ready for i in n.input) else later).append(n)
            if out and out[-1] is n:
                ready.update(n.output)
        assert len(later) < len(left)
        left = later
    return out



# Shapes first, folded after the anchors.
model, ok = onnxsim.simplify(model, skip_constant_folding=True)
assert ok
# What the example boxes pool of the photo (no Core ML op): they are all padding, which attention leaves out.
shapes = {v.name: v for v in onnx.shape_inference.infer_shapes(model).graph.value_info}
for n in [n for n in model.graph.node if n.op_type == "RoiAlign"]:
    model.graph.node.remove(n)
    dims = [d.dim_value for d in shapes[n.output[0]].type.tensor_type.shape.dim]
    model.graph.initializer.append(numpy_helper.from_array(np.zeros(dims, np.float32), n.output[0]))
anchored(model)
model, ok = onnxsim.simplify(model, tensor_size_threshold=SMALL)
assert ok

# Constants as initializers, no optional inputs left empty: onnx2torch takes Clip's bounds only so.
for n in model.graph.node:
    while n.input and not n.input[-1]:
        n.input.pop()
for n in [n for n in model.graph.node if n.op_type == "Constant" and n.attribute[0].name == "value"]:
    model.graph.node.remove(n)
    model.graph.initializer.append(numpy_helper.from_array(numpy_helper.to_array(n.attribute[0].t), n.output[0]))

# Every 32-bit weight of the file, by its bytes.
found = {}
original = onnx.load(graph, load_external_data=False).graph
for t in original.initializer:
    if t.data_type != 1:
        continue
    if external:
        at = {e.key: e.value for e in t.external_data}.get("offset", 0)
        found[file[int(at) :][: 4 * int(np.prod(t.dims))]] = int(at), tuple(t.dims)
    else:
        found[t.raw_data] = file.index(t.raw_data), tuple(t.dims)
# And of its constants.
for n in original.node:
    t = n.attribute[0].t if n.op_type == "Constant" and n.attribute[0].name == "value" else None
    if t is not None and t.data_type == 1 and len(t.raw_data) >= 4096:
        found[t.raw_data] = file.index(t.raw_data), tuple(t.dims)


def where(blob, kind):
    """dims (count, byte stride) from its offset in the file, and whether it is narrowed to 16 bits; or None."""
    if kind == 1:
        return narrowed(blob)
    if blob in found:
        return found[blob][0], [(len(blob) // 2, 2)], False
    # A part of one (attention's queries, keys and values are in one matrix).
    if len(blob) >= 4096 and (at := file.find(blob)) >= 0:
        return at, [(len(blob) // 2, 2)], False
    # A matrix the converter transposed.
    for data, (at, dims) in found.items():
        if len(data) == len(blob) and len(dims) == 2:
            a = np.frombuffer(data, "<f4").reshape(dims)
            if a.T.tobytes() == blob:
                r, c = dims
                return at, [(c, 4), (r, 4 * c), (2, 2)], False
    return None


# The same, rounded to 16 bits.
halves = {np.frombuffer(d, "<f4").astype("<f2").tobytes(): (at, dims) for d, (at, dims) in found.items()}


def narrowed(blob):
    """A 16-bit weight as where() places it: the 32-bit one of the file it rounds."""
    if blob in halves:
        return halves[blob][0], [(len(blob), 2)], True
    if len(blob) >= 4096:
        for data, (at, _) in halves.items():
            if (k := data.find(blob)) >= 0 and k % 2 == 0:
                return at + 2 * k, [(len(blob), 2)], True
    for data, (at, dims) in halves.items():
        if len(data) == len(blob) and len(dims) == 2 and np.frombuffer(data, "<f2").reshape(dims).T.tobytes() == blob:
            r, c = dims
            return at, [(c, 4), (r, 4 * c), (2, 2)], True
    return None


inputs = [(i.name, [d.dim_value for d in i.type.tensor_type.shape.dim]) for i in model.graph.input]
outputs = [o.name for o in model.graph.output]
net = convert(model).eval()
example = [torch.zeros(shape) for _, shape in inputs]
with torch.no_grad():
    traced = torch.jit.trace(net, example)
pipeline = ct.PassPipeline.DEFAULT
# What hangs on the anchors stays computed.
if "zero" in dict(inputs):
    pipeline.remove_passes(["common::const_elimination"])
mlmodel = ct.convert(
    traced,
    # 32-bit in and out, whatever it computes in: the app hands over and reads 32-bit floats.
    inputs=[ct.TensorType(name=n, shape=s, dtype=np.float32) for n, s in inputs],
    outputs=[ct.TensorType(name=n, dtype=np.float32) for n in outputs],
    convert_to="mlprogram",
    compute_precision=ct.precision.FLOAT16 if half else ct.precision.FLOAT32,
    minimum_deployment_target=ct.target.iOS18,
    pass_pipeline=pipeline,
    skip_model_load=True,
)
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as tmp:
    mlmodel.save(f"{tmp}/m.mlpackage")
    compiled = Path(ct.models.utils.compile_model(f"{tmp}/m.mlpackage", f"{tmp}/m.mlmodelc"))
    weights = (compiled / "weights/weight.bin").read_bytes()
    mil = (compiled / "model.mil").read_text()
    (out / "0.mil").write_text(mil)
    (out / "0.bin").write_bytes((compiled / "coremldata.bin").read_bytes())
blobs, missing = [], 0
for at in sorted({int(o) for o in re.findall(r"offset = (?:tensor<uint64, \[\]>|uint64)\((\d+)\)", mil)}):
    kind, size, data = struct.unpack("<IQQ", weights[at + 4 : at + 24])
    assert data == at + 64
    blob = weights[data : data + size]
    w = where(blob, kind)
    if w:
        blobs.append({"at": at, "src": w[0], "dims": w[1], "kind": kind} | ({"narrow": True} if w[2] else {}))
    else:
        missing += size
        blobs.append({"at": at, "hex": blob.hex(), "kind": kind})
    # The header, as the app writes it.
    assert weights[at : at + 64] == struct.pack("<IIQQ", 0xDEADBEEF, kind, size, data).ljust(64, b"\0"), kind
assert weights[:64] == struct.pack("<II", len(blobs), 2).ljust(64, b"\0")
# What is in no file: constants the converter folded, a few small ones.
assert missing < 4 << 20, (missing, sorted(len(b["hex"]) // 2 for b in blobs if "hex" in b)[-12:])
recipe = {"size": len(weights), "blobs": blobs}
(out / "0.json").write_text(json.dumps(recipe, separators=(",", ":")))
print(len(weights), len(blobs), "in hex:", missing, "inputs:", inputs, "outputs:", outputs)
