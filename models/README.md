# AI models

## Noise reduction

`rawnind/` holds the RawNIND UtNet2 denoisers RawVibes runs on the GPU
(`core/src/ai/`): a Bayer variant (packed RGGB in, demosaiced camera RGB
out) and a linear Rec.2020 variant for other sensors.

- Authors: Benoit Brummer and Christophe De Vleeschouwer, "Learning Joint
  Denoising, Demosaicing, and Compression from the Raw Natural Image Noise
  Dataset", arXiv:2501.08924 (2025).
- Code and original checkpoints: https://github.com/trougnouf/rawnind_jddc
  (checkpoints linked from its README; Bayer iteration 4,350,000, linear
  iteration 3,900,000).
- Weights licence: dual GPL-3.0 and CC-BY-4.0 (rawnind_jddc README).
  Training images: CC BY 4.0 / CC0 (Wikimedia Commons).
- RawVibes takes the ONNX export darktable ships (`rawdenoise-nind`,
  https://github.com/darktable-org/darktable-ai, release-5.6.0) and
  converts it with `tools/convert_rawnind.py` (`make models`) into flat
  f32 weights plus a tensor list. That script, with the sources above, is
  how these files are rebuilt.

## Masks

The networks of the AI masks (`core/src/segment.rs`) are not in this repository or in the packages: the app
downloads each the first time a mask needs it, into `~/.local/share/rawvibes/models` (`%LOCALAPPDATA%\rawvibes`
on Windows; the app's own folder on Android), and checks its SHA-256. ONNX Runtime (MIT) runs them.

| Network | For | Size | Licence |
|---|---|---|---|
| [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) HR matting, [ONNX export](https://huggingface.co/PinkPixel/birefnet-hr-matting-onnx) | Subject, background | 471 MB | MIT |
| [RMBG-1.4](https://huggingface.co/briaai/RMBG-1.4) | The same on Android, where BiRefNet needs too much memory | 88 MB | [BRIA](https://bria.ai/bria-huggingface-model-license-agreement/): free for non-commercial use only |
| [SAM 3](https://github.com/facebookresearch/sam3), [ONNX export](https://huggingface.co/xuckless/pixl-sam3-onnx) | Sky, people, vegetation and all else | 1.04 GB | [SAM License](sam3/LICENSE) |

`sam3/prompts.bin` is what SAM 3's text encoder makes of the words the masks look for (`WORDS` in
`core/src/segment.rs`): three tokens of 256 little-endian `f32` each. As a derivative of SAM 3 it is under the
SAM License in `sam3/LICENSE`, not under RawVibes' GPL; the app reads it as data.

`sam3/coreml/` is SAM 3's image encoder for Apple's Neural Engine, less its weights: `tools/convert_sam3_coreml.py`
makes it, and the app (`core/src/coreml.rs`) takes the weights from the ONNX export it downloads, into
`sam3-coreml` next to it (880 MB). It too is under the SAM License.

`sam3/encoder.onnx` is the same encoder for Android, a graph without its weights written by
`tools/convert_sam3_onnx.py`: it gives what the export gives in under 1 GB of memory instead of 5. Under the SAM License.

## Deblurring

The networks of the Deblur sliders (`core/src/deblur.rs`) are downloaded like the masks', from where their authors
(for NAFNet, the authors of the benchmark that measured it) publish them, and left as they are:

| Network | For | Size | Licence |
|---|---|---|---|
| [NAFNet](https://github.com/megvii-research/NAFNet)-64 trained on [UniMotionDeblur](https://huggingface.co/XintianMao1997/UniMotionDeblur), [as published by dbis](https://huggingface.co/Illaitar/dbis) | Motion blur | 271 MB | Apache 2.0 (weights), MIT (network) |
| [LaKDNet](https://github.com/lingyanruan/LaKDNet), [trained on LFDOF and DPDD](https://lakdnet.mpi-inf.mpg.de/) | Out of focus | 71 MB | AGPL 3.0 |

`deblur/*.onnx` are their graphs without weights, written from scratch by `tools/convert_deblur.py`: each weight is a
byte range of the downloaded file. On Android the ONNX Runtime runs them on the GPU (WebGPU over Vulkan), or on the
processor where it cannot.

## iPadOS

iPadOS has no ONNX Runtime: Core ML runs the networks there, as programs less their weights that
`tools/convert_coreml.py` writes from the ONNX graphs, each weight a byte range of the file the app downloads anyway (as
`sam3/coreml/`), in `coreml/` by that file's name: `sam3-decoder` (SAM 3's decoder, under the SAM License), `nafnet` and
`lakdnet` (under their networks' licences). The app puts each together with its weights the first time, next to the
download. `nafnet` and `lakdnet` take their weights in 16 bits, for the Neural Engine, and deblur so on a Mac with Apple
silicon too, on the Neural Engine and on the GPU at once. SAM 3's decoder runs on the Mac's GPU, in 32 bits: in 16 Core
ML takes minutes to load it. The subject and the background come from Apple's Vision instead of BiRefNet, which is too
large for an iPad: nothing to download for them.
