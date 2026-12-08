#!/usr/bin/env python3
"""SAM 3's image encoder as four Core ML programs the Neural Engine runs whole.

Writes, for each program N, N.mil and N.bin (a compiled model less its weights)
and N.json: where in sam3-encoder.onnx each weight is (byte offset, then
[count, byte stride] an axis), so that the app rebuilds the weights from the
file it downloads anyway (core/src/coreml.rs: raise its VERSION after a change). What is in no file is in hex.

Usage: convert_sam3_coreml.py <sam3-encoder.onnx> <out dir>   (models/sam3/coreml)
Needs: macOS, Python 3.11, coremltools 9, onnx, numpy.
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
from coremltools.converters.mil import Builder as mb

file = Path(sys.argv[1]).read_bytes()
start = np.frombuffer(file, np.uint8).__array_interface__["data"][0]
tensors = {}
for t in onnx.load_from_string(file).graph.initializer:
    if t.data_type == 10:
        at = file.index(t.raw_data)
        tensors[t.name.removesuffix("__fp16")] = np.frombuffer(file, "<f2", len(t.raw_data) // 2, at).reshape(t.dims)
    elif t.data_type == 1:
        tensors[t.name] = np.frombuffer(t.raw_data, "<f4").reshape(t.dims).astype("<f2")
matmuls = [tensors[n] for n in tensors if n.startswith("onnx::MatMul_")]
assert len(matmuls) == 4 * 32
views = {}


def use(view, shape=None):
    """A weight: a view of the file, remembered by its bytes."""
    views[view.tobytes()] = view
    return np.ascontiguousarray(view).reshape(shape or view.shape).astype(np.float32)


def named(name):
    return use(tensors["model.backbone.vision_backbone." + name])


def norm(x, name):
    return mb.layer_norm(x=x, axes=[1], gamma=named(name + ".weight"), beta=named(name + ".bias"), epsilon=1e-5)


def linear(x, weight, bias):
    return mb.conv(x=x, weight=weight[:, :, None, None], bias=bias, pad_type="valid")


def attention(x, i, batch, n):
    qkv = matmuls[4 * i].T
    bias = tensors[f"model.backbone.vision_backbone.trunk.blocks.{i}.attn.qkv.bias"]
    cos, sin = [
        use(tensors[f"model.backbone.vision_backbone.trunk.blocks.{7 if n > 576 else 0}.attn.freqs_cis_{p}"].T, (1, 1, 32, n))
        for p in ("real", "imag")
    ]

    def heads(k, rotary):
        w, b = qkv[1024 * k :][:1024], bias[1024 * k :][:1024]
        if rotary:
            # Real and imaginary parts, interleaved in each head, into halves of it.
            w, b = w.reshape(16, 32, 2, 1024).transpose(0, 2, 1, 3), b.reshape(16, 32, 2).transpose(0, 2, 1)
        y = mb.reshape(x=linear(x, use(w, (1024, 1024)), use(b, (1024,))), shape=[batch, 16, 64, n])
        if not rotary:
            return y
        re, im = mb.split(x=y, num_splits=2, axis=2)
        turned = [
            mb.sub(x=mb.mul(x=re, y=cos), y=mb.mul(x=im, y=sin)),
            mb.add(x=mb.mul(x=re, y=sin), y=mb.mul(x=im, y=cos)),
        ]
        return mb.concat(values=turned, axis=2)

    q, k, v = mb.mul(x=heads(0, True), y=np.float32(0.125)), heads(1, True), heads(2, False)

    def look(q):
        return mb.matmul(x=v, y=mb.softmax(x=mb.matmul(x=q, y=k, transpose_x=True), axis=-1), transpose_y=True)

    # All 5184 × 5184 at once is too much for the Neural Engine.
    y = mb.concat(values=[look(p) for p in mb.split(x=q, num_splits=9, axis=3)], axis=3) if n > 576 else look(q)
    proj = use(matmuls[4 * i + 1].T)
    return linear(mb.reshape(x=y, shape=[batch, 1024, 1, n]), proj, named(f"trunk.blocks.{i}.attn.proj.bias"))


def block(x, i):
    name = f"trunk.blocks.{i}."
    y = norm(x, name + "norm1")
    if i % 8 == 7:
        y = attention(mb.reshape(x=y, shape=[1, 1024, 1, 5184]), i, 1, 5184)
    else:
        # 3 × 3 windows of 24 × 24.
        y = mb.transpose(x=mb.reshape(x=y, shape=[1024, 3, 24, 3, 24]), perm=[1, 3, 0, 2, 4])
        y = attention(mb.reshape(x=y, shape=[9, 1024, 1, 576]), i, 9, 576)
        y = mb.transpose(x=mb.reshape(x=y, shape=[3, 3, 1024, 24, 24]), perm=[2, 0, 3, 1, 4])
    x = mb.add(x=x, y=mb.reshape(x=y, shape=[1, 1024, 72, 72]))
    y = linear(norm(x, name + "norm2"), use(matmuls[4 * i + 2].T), named(name + "mlp.fc1.bias"))
    y = linear(mb.gelu(x=y, mode="EXACT"), use(matmuls[4 * i + 3].T), named(name + "mlp.fc2.bias"))
    return mb.add(x=x, y=y)


def pyramid(x):
    def conv(x, layer, pad, **kw):
        w, b = named(layer + ".weight"), named(layer + ".bias")
        return mb.conv(x=x, weight=w, bias=b, pad_type="custom", pad=[pad] * 4, **kw)

    def up(x, name):
        w, b = named(name + ".weight"), named(name + ".bias")
        return mb.conv_transpose(x=x, weight=w, bias=b, strides=[2, 2], pad_type="valid")

    def level(x, k):
        return conv(conv(x, f"convs.{k}.conv_1x1", 0), f"convs.{k}.conv_3x3", 1, name=f"fpn_{k}")

    finest = up(mb.gelu(x=up(x, "convs.0.dconv_2x2_0"), mode="EXACT"), "convs.0.dconv_2x2_1")
    return level(finest, 0), level(up(x, "convs.1.dconv_2x2"), 1), level(x, 2)


def program(c):
    # The first takes the photo's 14 × 14 patches as channels: the Neural Engine is slow to compile such a kernel.
    shape = (1, 588 if c == 0 else 1024, 72, 72)

    @mb.program(input_specs=[mb.TensorSpec(shape=shape)], opset_version=ct.target.macOS14)
    def prog(x):
        if c == 0:
            patch = tensors["model.backbone.vision_backbone.trunk.patch_embed.proj.weight"]
            x = mb.conv(x=x, weight=use(patch, (1024, 588, 1, 1)), pad_type="valid")
            place = tensors["12648"].reshape(1024, 1, 24, 1, 24)
            place = use(np.broadcast_to(place, (1024, 3, 24, 3, 24)), (1, 1024, 72, 72))
            x = norm(mb.add(x=x, y=place), "trunk.ln_pre")
        for i in range(8 * c, 8 * c + 8):
            x = block(x, i)
        return pyramid(x) if c == 3 else mb.identity(x=x, name="out")

    return prog


out = Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
for c in range(4):
    views.clear()
    model = ct.convert(
        program(c),
        convert_to="mlprogram",
        compute_precision=ct.precision.FLOAT16,
        minimum_deployment_target=ct.target.macOS14,
        skip_model_load=True,
    )
    with tempfile.TemporaryDirectory() as tmp:
        model.save(f"{tmp}/m.mlpackage")
        compiled = Path(ct.models.utils.compile_model(f"{tmp}/m.mlpackage", f"{tmp}/m.mlmodelc"))
        weights = (compiled / "weights/weight.bin").read_bytes()
        mil = (compiled / "model.mil").read_text()
        (out / f"{c}.mil").write_text(mil)
        (out / f"{c}.bin").write_bytes((compiled / "coremldata.bin").read_bytes())
    blobs = []
    for at in sorted({int(o) for o in re.findall(r"offset = tensor<uint64, \[\]>\((\d+)\)", mil)}):
        size, data = struct.unpack("<QQ", weights[at + 8 : at + 24])
        assert data == at + 64
        blob, view = weights[data : data + size], views.get(weights[data : data + size])
        src = -1 if view is None else view.__array_interface__["data"][0] - start
        if 0 <= src < len(file):
            blobs.append({"at": at, "src": src, "dims": list(zip(view.shape, view.strides))})
        else:
            assert size <= 2048, (c, at, size)
            blobs.append({"at": at, "hex": blob.hex()})
        # The header, as the app writes it.
        assert weights[at : at + 64] == struct.pack("<IIQQ", 0xDEADBEEF, 1, size, data).ljust(64, b"\0")
    assert weights[:64] == struct.pack("<II", len(blobs), 2).ljust(64, b"\0")
    (out / f"{c}.json").write_text(json.dumps({"size": len(weights), "blobs": blobs}, separators=(",", ":")))
    print(c, len(weights), len(blobs), sum("hex" in b for b in blobs))
