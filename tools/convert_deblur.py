#!/usr/bin/env python3
"""The graphs of the two AI deblurring networks, without their weights.

Writes nafnet.onnx (motion blur) and lakdnet.onnx (out of focus): ONNX graphs of one 512 × 512 tile whose weights are
"external data", byte ranges of the files their authors publish. The app downloads those as they are and puts the graph
next to them (core/src/deblur.rs), so no converted weights have to be hosted.

Usage: convert_deblur.py <dbis-NAFNet-UniMotionDeblur.safetensors> <train_on_lfdpdd_s.pth> <out dir>   (models/deblur)
Needs: Python 3.11, onnx, numpy.
"""

import json
import pickle
import struct
import sys
import zipfile
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

TILE = 512


def safetensors(path):
    """name → (shape, byte offset) of a file of float32 tensors."""
    with open(path, "rb") as f:
        n = struct.unpack("<Q", f.read(8))[0]
        header = json.loads(f.read(n))
    header.pop("__metadata__", None)
    assert all(t["dtype"] == "F32" for t in header.values())
    return {k: (t["shape"], 8 + n + t["data_offsets"][0]) for k, t in header.items()}


def pth(path):
    """The same of a PyTorch checkpoint, whose zip stores its tensors uncompressed. Runs none of its code."""
    z = zipfile.ZipFile(path)
    pkl = next(i.filename for i in z.infolist() if i.filename.endswith("/data.pkl"))

    def rebuild(storage, offset, size, stride, *_):
        dense = [int(np.prod(size[i + 1:])) for i in range(len(size))]
        assert list(stride) == dense or 1 in size, (size, stride)
        return list(size), storage, offset

    class Reader(pickle.Unpickler):
        def find_class(self, module, name):
            if name == "_rebuild_tensor_v2":
                return rebuild
            if (module, name) == ("collections", "OrderedDict"):
                return dict
            if module == "torch" and name == "FloatStorage":
                return name
            raise pickle.UnpicklingError(f"{module}.{name}")

        def persistent_load(self, pid):
            assert pid[1] == "FloatStorage", pid
            return pid[2]

    out = {}
    with open(path, "rb") as f:
        for k, (size, storage, offset) in Reader(z.open(pkl)).load().items():
            info = z.getinfo(pkl.replace("data.pkl", f"data/{storage}"))
            assert info.compress_type == zipfile.ZIP_STORED
            # The file's own header, whose extra field the central directory does not repeat.
            f.seek(info.header_offset + 26)
            name, extra = struct.unpack("<HH", f.read(4))
            out[k] = size, info.header_offset + 30 + name + extra + 4 * offset
    return out


class Graph:
    def __init__(self, weights, file):
        self.weights, self.file, self.nodes, self.inits, self.used = weights, file, [], {}, set()

    def op(self, kind, *inputs, **attrs):
        out = f"t{len(self.nodes)}"
        self.nodes.append(helper.make_node(kind, list(inputs), [out], **attrs))
        return out

    def const(self, value, dtype=np.float32):
        v = np.array(value, dtype)
        name = f"c_{v.dtype}_{'_'.join(map(str, v.flatten()))}_{v.ndim}"
        self.inits.setdefault(name, numpy_helper.from_array(v, name))
        return name

    def shape(self, name):
        return self.weights[name][0]

    def weight(self, name, shape=None):
        """A weight of the file, seen as `shape`."""
        size, at = self.weights[name]
        self.used.add(name)
        t = TensorProto(name=name, data_type=TensorProto.FLOAT, dims=shape or size)
        t.data_location = TensorProto.EXTERNAL
        for k, v in (("location", self.file), ("offset", at), ("length", 4 * int(np.prod(size)))):
            t.external_data.add(key=k, value=str(v))
        self.inits[name] = t
        return name

    def conv(self, x, name, groups=1, stride=1):
        k = self.shape(f"{name}.weight")[-1]
        w = [self.weight(f"{name}.{p}") for p in ("weight", "bias") if f"{name}.{p}" in self.weights]
        pad = 0 if stride > 1 else k // 2
        return self.op("Conv", x, *w, kernel_shape=[k, k], strides=[stride] * 2, pads=[pad] * 4, group=groups)

    def depthwise(self, x, name):
        return self.conv(x, name, groups=self.shape(f"{name}.weight")[0])

    def norm(self, x, eps):
        """LayerNorm over the channels, without scale and shift."""
        d = self.op("Sub", x, self.op("ReduceMean", x, axes=[1]))
        var = self.op("ReduceMean", self.op("Mul", d, d), axes=[1])
        return self.op("Div", d, self.op("Sqrt", self.op("Add", var, self.const(eps))))

    def gelu(self, x):
        e = self.op("Erf", self.op("Div", x, self.const(2**0.5)))
        return self.op("Mul", self.op("Mul", x, self.op("Add", e, self.const(1.0))), self.const(0.5))

    def halves(self, x):
        n = len(self.nodes)
        self.nodes.append(helper.make_node("Split", [x], [f"t{n}", f"t{n}b"], axis=1))
        return f"t{n}", f"t{n}b"

    def shuffle(self, x):
        return self.op("DepthToSpace", x, blocksize=2, mode="CRD")

    def unshuffle(self, x, c, side):
        """PyTorch's PixelUnshuffle: SpaceToDepth orders its channels another way."""
        r = self.op("Reshape", x, self.const([1, c, side // 2, 2, side // 2, 2], np.int64))
        r = self.op("Transpose", r, perm=[0, 1, 3, 5, 2, 4])
        return self.op("Reshape", r, self.const([1, 4 * c, side // 2, side // 2], np.int64))

    def blocks(self, x, block, p, first):
        """`block` after `block`, as many as there are weights named `p`.N.`first`."""
        n = sum(k.startswith(f"{p}.") and k.endswith(f".{first}") for k in self.weights)
        assert n
        for i in range(n):
            x = block(x, f"{p}.{i}.")
        return x

    def save(self, out, path):
        unused = set(self.weights) - self.used
        assert not unused, unused
        self.nodes.append(helper.make_node("Identity", [out], ["sharp"]))
        tile = [1, 3, TILE, TILE]
        ends = [helper.make_tensor_value_info(n, TensorProto.FLOAT, tile) for n in ("image", "sharp")]
        graph = helper.make_graph(self.nodes, path.stem, ends[:1], ends[1:], list(self.inits.values()))
        model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 17)], ir_version=8)
        path.write_bytes(model.SerializeToString())
        print(f"{path}: {len(graph.node)} nodes, {path.stat().st_size} bytes, {len(self.used)} weights")


def nafnet(g):
    """NAFNet (Chen et al. 2022), its layer norms' scale and shift folded into the next convolution (dbis). The channel
    attention sees the tile: about the window its authors' TLC gives it."""

    def block(x, p):
        a, b = g.halves(g.depthwise(g.conv(g.norm(x, 1e-6), p + "conv1"), p + "conv2"))
        y = g.op("Mul", a, b)
        y = g.op("Mul", y, g.conv(g.op("GlobalAveragePool", y), p + "sca"))
        y = g.op("Add", x, g.conv(y, p + "conv3"))
        a, b = g.halves(g.conv(g.norm(y, 1e-6), p + "conv4"))
        return g.op("Add", y, g.conv(g.op("Mul", a, b), p + "conv5"))

    x, skips = g.conv("image", "intro"), []
    for i in range(4):
        x = g.blocks(x, block, f"encoders.{i}", "conv1.weight")
        skips.append(x)
        x = g.conv(x, f"downs.{i}", stride=2)
    x = g.blocks(x, block, "middle_blks", "conv1.weight")
    for i in range(4):
        x = g.op("Add", g.shuffle(g.conv(x, f"ups.{i}.0")), skips.pop())
        x = g.blocks(x, block, f"decoders.{i}", "conv1.weight")
    return g.op("Add", g.conv(x, "ending"), "image")


def lakdnet(g):
    """LaKDNet (Ruan et al. 2023), the small one."""

    def norm(x, p):
        c = g.shape(f"{p}.body.weight")[0]
        w, b = (g.weight(f"{p}.body.{n}", [1, c, 1, 1]) for n in ("weight", "bias"))
        return g.op("Add", g.op("Mul", g.norm(x, 1e-5), w), b)

    def block(x, p):
        z = norm(x, p + "norm1")
        m = z
        for i in (1, 2):
            m = g.op("Add", g.gelu(g.depthwise(m, f"{p}mixer.dense_depth_{i}")), z)
            m = g.op("Add", z, g.gelu(g.conv(m, f"{p}mixer.dense_point_{i}")))
        y = norm(g.op("Add", x, m), p + "norm2")
        a, b = g.halves(g.depthwise(g.conv(y, p + "ffn.project_in"), p + "ffn.dwconv"))
        return g.op("Add", x, g.conv(g.op("Mul", g.gelu(a), b), p + "ffn.project_out"))

    x, side, skips = g.conv("image", "embed"), TILE, []
    for i, down in enumerate(("down1_2", "down2_3", "down3_4"), 1):
        x = g.blocks(x, block, f"encoder_level{i}", "norm1.body.weight")
        skips.append(x)
        x = g.unshuffle(g.conv(x, f"{down}.body.0"), g.shape(f"{down}.body.0.weight")[0], side)
        side //= 2
    x = g.blocks(x, block, "latent", "norm1.body.weight")
    for i, up in zip((3, 2, 1), ("up4_3", "up3_2", "up2_1")):
        x = g.op("Concat", g.shuffle(g.conv(x, f"{up}.body.0")), skips.pop(), axis=1)
        if i > 1:
            x = g.conv(x, f"reduce_chan_level{i}")
        x = g.blocks(x, block, f"decoder_level{i}", "norm1.body.weight")
    return g.op("Add", g.conv(x, "output"), "image")


def main():
    motion, focus, out = map(Path, sys.argv[1:4])
    out.mkdir(parents=True, exist_ok=True)
    for name, weights, net, file in (
        ("nafnet", safetensors(motion), nafnet, "nafnet.safetensors"),
        ("lakdnet", pth(focus), lakdnet, "lakdnet.pth"),
    ):
        g = Graph(weights, file)
        g.save(net(g), out / f"{name}.onnx")


if __name__ == "__main__":
    main()
