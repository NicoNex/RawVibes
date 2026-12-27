#!/usr/bin/env python3
"""SAM 3's image encoder as an ONNX graph a phone has the memory for, without its weights.

The export the app downloads keeps its 16 bit weights twice as large in memory and lets each of 5184 patches look at all
the others at once: 5 GB. This graph turns each weight into 32 bits only while it is used (the session must not fold
constants: core/src/segment.rs loads it with the optimiser off) and lets the patches look a ninth at a time: under 1 GB.
Its weights are "external data", byte ranges of sam3-encoder.onnx.

Usage: convert_sam3_onnx.py <sam3-encoder.onnx> <out.onnx>   (models/sam3/encoder.onnx)
Needs: Python 3.11, onnx, numpy.
"""

import sys
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

source = Path(sys.argv[1])
file = source.read_bytes()
tensors = {t.name.removesuffix("__fp16"): t for t in onnx.load_from_string(file).graph.initializer if t.dims}
matmuls = [n for n in tensors if n.startswith("onnx::MatMul_")]
assert len(matmuls) == 4 * 32
nodes, inits = [], {}
latest = "image"  # what the graph has computed so far


def op(kind, *inputs, outputs=1, name=None, **attrs):
    out = [name] if name else [f"t{len(nodes)}_{i}" for i in range(outputs)]
    nodes.append(helper.make_node(kind, list(inputs), out, **attrs))
    return out[0] if outputs == 1 else out


def const(value, dtype=np.int64):
    v = np.array(value, dtype)
    name = f"c{v.dtype}_{'_'.join(map(str, v.flatten()))}_{v.ndim}"
    inits.setdefault(name, numpy_helper.from_array(v, name))
    return name


def after(x, shape, y):
    """x, of `shape`, not made before y is: the runtime else makes all it can at the start, and keeps it."""
    return op("Reshape", x, op("Concat", op("Shape", y, start=0, end=0), const(shape), axis=0))


def weight(name):
    """A weight of the file, in 32 bits from here on."""
    t = tensors[name]
    if t.data_type == TensorProto.FLOAT:
        # 11 kB of biases, at any byte of the file, where a float may not be: in the graph.
        inits[name] = numpy_helper.from_array(numpy_helper.to_array(t), name)
        return name
    if name not in inits:
        w = TensorProto(name=name, data_type=t.data_type, dims=t.dims, data_location=TensorProto.EXTERNAL)
        for k, v in (("location", "sam3-encoder.onnx"), ("offset", file.index(t.raw_data)), ("length", len(t.raw_data))):
            w.external_data.add(key=k, value=str(v))
        inits[name] = w
    return op("Cast", after(name, t.dims, latest), to=TensorProto.FLOAT)


def named(name):
    return weight("model.backbone.vision_backbone." + name)


def reshape(x, *shape):
    return op("Reshape", x, const(shape))


def norm(x, name):
    return op("LayerNormalization", x, named(name + ".weight"), named(name + ".bias"), axis=-1, epsilon=1e-5)


def linear(x, matmul, bias):
    return op("Add", op("MatMul", x, weight(matmul)), named(bias))


def attention(x, i, batch, n):
    qkv = reshape(linear(x, matmuls[4 * i], f"trunk.blocks.{i}.attn.qkv.bias"), batch, n, 3, 16, 64)
    parts = op("Split", op("Transpose", qkv, perm=[2, 0, 3, 1, 4]), outputs=3, axis=0, num_outputs=3)
    q, k, v = [op("Squeeze", p, const([0])) for p in parts]
    cos, sin = [named(f"trunk.blocks.{7 if n > 576 else 0}.attn.freqs_cis_{p}") for p in ("real", "imag")]

    def turned(y):
        parts = op("Split", reshape(y, batch, 16, n, 32, 2), outputs=2, axis=-1, num_outputs=2)
        re, im = [op("Squeeze", p, const([-1])) for p in parts]
        a = op("Sub", op("Mul", re, cos), op("Mul", im, sin))
        b = op("Add", op("Mul", re, sin), op("Mul", im, cos))
        return op("Concat", a, b, axis=-1)

    q, k = op("Mul", turned(q), const(0.125, np.float32)), op("Transpose", turned(k), perm=[0, 1, 3, 2])

    def look(q):
        return op("MatMul", op("Softmax", op("MatMul", q, k), axis=-1), v)

    if n > 576:
        looks = []
        for part in op("Split", q, outputs=9, axis=2, num_outputs=9):
            looks.append(look(after(part, [batch, 16, n // 9, 64], looks[-1]) if looks else part))
        y = op("Concat", *looks, axis=2)
    else:
        y = look(q)
    y = reshape(op("Transpose", y, perm=[0, 2, 1, 3]), batch, n, 1024)
    return linear(y, matmuls[4 * i + 1], f"trunk.blocks.{i}.attn.proj.bias")


def block(x, i):
    global latest
    latest = x
    name = f"trunk.blocks.{i}."
    y = norm(x, name + "norm1")
    if i % 8 == 7:
        y = attention(reshape(y, 1, 5184, 1024), i, 1, 5184)
    else:
        # 3 × 3 windows of 24 × 24.
        y = op("Transpose", reshape(y, 3, 24, 3, 24, 1024), perm=[0, 2, 1, 3, 4])
        y = attention(reshape(y, 9, 576, 1024), i, 9, 576)
        y = op("Transpose", reshape(y, 3, 3, 24, 24, 1024), perm=[0, 2, 1, 3, 4])
    x = latest = op("Add", x, reshape(y, 1, 72, 72, 1024))
    y = op("Gelu", linear(norm(x, name + "norm2"), matmuls[4 * i + 2], name + "mlp.fc1.bias"))
    return op("Add", x, linear(y, matmuls[4 * i + 3], name + "mlp.fc2.bias"))


def pyramid(x):
    global latest
    latest = x

    def conv(x, layer, pad, **kw):
        return op("Conv", x, named(layer + ".weight"), named(layer + ".bias"), pads=[pad] * 4, **kw)

    def up(x, name):
        return op("ConvTranspose", x, named(name + ".weight"), named(name + ".bias"), strides=[2, 2])

    def level(x, k):
        conv(conv(x, f"convs.{k}.conv_1x1", 0), f"convs.{k}.conv_3x3", 1, name=f"fpn_{k}")

    level(up(op("Gelu", up(x, "convs.0.dconv_2x2_0")), "convs.0.dconv_2x2_1"), 0)
    level(up(x, "convs.1.dconv_2x2"), 1)
    level(x, 2)


def positions():
    """Where each patch is: sines of its row in the first half of the channels, of its column in the others."""
    at = (np.arange(72) + 1) / (72 + 1e-6) * 2 * np.pi
    waves = at[:, None] / 10000 ** (2 * (np.arange(128) // 2) / 128)
    waves = np.where(np.arange(128) % 2, np.cos(waves), np.sin(waves)).astype(np.float32).T
    for name, shape in (("rows", (1, 128, 72, 1)), ("columns", (1, 128, 1, 72))):
        inits[name] = numpy_helper.from_array(waves.reshape(shape), name)
    whole = const([1, 128, 72, 72])
    op("Concat", op("Expand", "rows", whole), op("Expand", "columns", whole), axis=1, name="pos_2")


x = op("Conv", "image", named("trunk.patch_embed.proj.weight"), strides=[14, 14])
place = op("Tile", reshape(weight("12648"), 1, 1024, 24, 24), const([1, 1, 3, 3]))
x = norm(op("Transpose", op("Add", x, place), perm=[0, 2, 3, 1]), "trunk.ln_pre")
for i in range(32):
    x = block(x, i)
pyramid(op("Transpose", x, perm=[0, 3, 1, 2]))
positions()

outputs = [("fpn_0", 288), ("fpn_1", 144), ("fpn_2", 72), ("pos_2", 72)]
graph = helper.make_graph(
    nodes,
    "sam3-encoder",
    [helper.make_tensor_value_info("image", TensorProto.FLOAT, [1, 3, 1008, 1008])],
    [helper.make_tensor_value_info(n, TensorProto.FLOAT, [1, 256, s, s]) for n, s in outputs],
    list(inits.values()),
)
model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 20)], ir_version=9)
Path(sys.argv[2]).write_bytes(model.SerializeToString())
