<div align="center">

<img src="data/io.github.rawvibes.RawVibes.svg" width="112" alt="RawVibes app icon">

# RawVibes: free, open-source RAW photo editor

### For Linux, macOS, Windows and Android. AI masks on your device, HDR export, and every look you grade becomes a LUT for your camera.

[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
[![Latest release](https://img.shields.io/github/v/release/NicoNex/RawVibes?include_prereleases&label=release)](https://github.com/NicoNex/RawVibes/releases/latest)
![Linux · macOS · Windows · Android · iPad](https://img.shields.io/badge/platform-Linux%20·%20macOS%20·%20Windows%20·%20Android%20·%20iPad-lightgrey)
![AI masks on your device](https://img.shields.io/badge/AI%20masks-on%20your%20device-e0a040)
![HDR preview and export](https://img.shields.io/badge/HDR-preview%20%2B%20export-f59e0b)
![Rust, 2024 edition](https://img.shields.io/badge/Rust-2024_edition-orange?logo=rust)
![GPU: Vulkan · Metal · DirectX 12](https://img.shields.io/badge/GPU-Vulkan%20·%20Metal%20·%20DirectX%2012-8b5cf6)

**[Download RawVibes](https://github.com/NicoNex/RawVibes/releases/latest)** ·
[Screenshots](#a-native-app-on-every-screen) ·
[Features](#features) ·
[Supported cameras](#supported-cameras-and-profiles) ·
[Install](#install) ·
[FAQ](#faq)

<img src="docs/screenshots/qt-split.jpg" alt="RawVibes, a free open-source RAW photo editor: before and after split on a Lumix S9 RAW of an Icelandic sunset, with histogram, white balance and filmstrip" width="100%">

</div>

RawVibes develops RAW files from Panasonic, Canon, Nikon, Sony, Fujifilm and most other
cameras on your GPU. Grade them with colour wheels, curves and your LUT library. Select the
sky or the subject with AI that runs on your own machine. Then export the photo at full
resolution, in SDR or in HDR, and the same grade as a `.cube` or `.vlt` LUT your camera can load.

## Why RawVibes?

RawVibes started as VibingLUT, a workbench for building and converting 3D LUTs.
Its author shoots a Lumix S9 and wanted one app that goes from the RW2 to the
finished photo, and from the look built on that photo to a LUT loaded into the
camera.

If you develop with darktable, RawTherapee or Lightroom, RawVibes is an alternative
built around one idea: the look you grade on a photo is also a LUT you can take
with you.

- **One photo, two outputs.** The Photo tab holds what only a still can have:
  noise reduction, sharpening, lens corrections, crop, vignette, grain. The Grade tab holds
  what a LUT can carry: tone, colour, curves, LUTs. Export the photo with both, or the Grade
  alone as a LUT, and the camera shows the look you built in the app.
- **AI masks that stay on your device.** One click selects the sky, the subject, people
  or the background. Each mask carries every tool of the Grade tab. The networks run
  locally, without an account.
- **HDR from the RAW you already shot.** A RAW holds stops of highlight that an
  SDR JPEG throws away. RawVibes keeps them for HDR screens: an Ultra HDR JPEG with
  an ISO 21496-1 gain map (the format Android, iOS and Chrome read), or JPEG XL,
  AVIF and PNG in Rec.2100 PQ. Your grade and LUTs look the same in both.
- **LUTs that change camera.** LUT Lab converts a LUT from one log profile to another, so
  a Fujifilm F-Log2 C film simulation works on a Panasonic in V-Log.
- **On the GPU from the first pixel.** Demosaicing, development, lens corrections, grade
  and AI denoise run through wgpu: Vulkan on Linux and Android, Metal on Apple devices,
  DirectX 12 or Vulkan on Windows. Sliders draw a fast draft while you drag and the
  full-quality frame when you stop.
- **Published algorithms.** RCD demosaicing, inpaint-opposed highlight
  reconstruction, Richardson–Lucy capture sharpening, lensfun's lens models and the
  RawNIND neural denoiser: ports of the methods darktable and RawTherapee ship.
- **Your files stay as they are.** Edits are saved as you make them in a small
  sidecar next to the photo (`photo.RW2.rawvibes.json`). Every RawVibes app reads the same
  sidecar.

---

## A native app on every screen

Four interfaces, each made for the system it runs on, share one Rust engine. An edit
started in one opens in the others.

| System | Interface | How to get it |
|---|---|---|
| **Linux** | GTK 4 / libadwaita, or Qt 6 | [Arch Linux packages](https://github.com/NicoNex/RawVibes/releases/latest), or [from source](#from-source-any-linux) |
| **Windows** (x64) | Qt 6 | [Installer](https://github.com/NicoNex/RawVibes/releases/latest) |
| **macOS** (Apple silicon) | Qt 6, or SwiftUI (macOS 27.2 or later) | [Disk images](https://github.com/NicoNex/RawVibes/releases/latest) |
| **Android** phones and tablets | Jetpack Compose, Material 3 Expressive | [APK](https://github.com/NicoNex/RawVibes/releases/latest), Android 9 or later, arm64 |
| **iPad** | SwiftUI (iPadOS 27 or later) | [From source](#ipad-and-macos-the-swiftui-app) |

### Linux: GTK 4 and libadwaita

At home on GNOME.

<img src="docs/screenshots/gtk-photo.jpg" alt="RawVibes on Linux with the GTK 4 and libadwaita interface, developing a Lumix S9 RAW of a sunset over an Icelandic glacier lagoon" width="100%">

### Linux, Windows and macOS: Qt 6

The same editor on all three desktops, with the photo on an HDR swapchain when the screen has HDR.

<img src="docs/screenshots/qt-photo.jpg" alt="RawVibes with the Qt 6 interface for Linux, Windows and macOS: RAW development with histogram, HDR headroom, white balance and filmstrip" width="100%">

### Android tablets

The tools float in a panel beside the photo.

<img src="docs/screenshots/android-tablet-grade.jpg" alt="RawVibes RAW editor on an Android tablet: curves and primary colour wheels in a floating panel beside an Icelandic sunset" width="100%">

### Android phones

RAW development, curves, colour wheels and masks under your thumb.

<p align="center">
<img src="docs/screenshots/android-library.jpg" alt="RawVibes on an Android phone: a folder of RAW photos from Iceland" width="24%">
<img src="docs/screenshots/android-photo.jpg" alt="RawVibes on an Android phone developing a RAW photo: white balance, exposure, shadows and highlights" width="24%">
<img src="docs/screenshots/android-curves.jpg" alt="Tone curves on a RAW photo in RawVibes for Android" width="24%">
<img src="docs/screenshots/android-wheels.jpg" alt="Primary colour wheels on a RAW photo in RawVibes for Android" width="24%">
</p>

### macOS: SwiftUI

A native Mac app in Liquid Glass, with the menu bar, the trackpad's gestures and its haptics.

<img src="docs/screenshots/macos-swiftui.jpg" alt="RawVibes for macOS in SwiftUI: grading a Lumix S9 RAW of an Icelandic glacier lagoon, with the tools in a floating glass panel and the filmstrip below" width="100%">

### iPad: SwiftUI

The same app, for fingers and Pencil. Photos and LUTs are exported to the Files app, where the editor then takes you; a photo
can go to Photos too, and a LUT to a camera's memory card.

<p align="center">
<img src="docs/screenshots/ipad-grade.jpg" alt="RawVibes on an iPad grading a RAW photo from Iceland: histogram, warmth and tone in a floating panel" width="49%">
<img src="docs/screenshots/ipad-luts.jpg" alt="RawVibes on an iPad browsing a folder of .cube LUTs, each shown on the photo being edited" width="49%">
</p>

---

## Features

### Browse a folder of RAW photos

<img src="docs/screenshots/qt-library.jpg" alt="RawVibes browsing a folder of RAW photos from Iceland: RW2 thumbnails with star ratings, the RAW filter, and six photos selected for editing" width="100%">

RawVibes starts by asking for a folder and shows its photos, RAWs included, as
thumbnails you can read. Show only the RAWs, or only the JPEGs and other formats; sort by name, date,
stars, type or size; go into subfolders. Click the photos to edit (`Shift` for a whole
row of them), or double-click one to see it large and move through the folder with the
arrow keys. *Edit* takes the selected ones to the editor, and `Ctrl+B` comes back for
more. Photos opened from your file manager, one or several, go straight to the editor.

### Develop the RAW

The Photo tab follows the order you develop in: light and colour, detail, lens,
geometry.

- **White balance** as shot, from presets (daylight, cloudy, shade, tungsten,
  fluorescent, flash), from a grey you pick on the photo, or by temperature and tint.
- **Exposure** with **inpaint-opposed highlight reconstruction**, so clipped skies
  keep their colour.
- **RCD demosaicing** for Bayer sensors; X-Trans goes through rawler's Markesteijn
  path.
- **Noise reduction, classic or AI.** Classic: non-local means on luminance and
  wavelets on chrominance. AI: the RawNIND UtNet2 network (the weights darktable
  ships), running on the GPU in our own WGSL shaders. A 24 MP RW2 takes about
  2 seconds on an RTX 4070 Ti SUPER.
- **AI deblur** for RAWs, of the whole photo or of a mask: *Motion blur* (a shaking camera, a
  subject that moved) by NAFNet, *Out of focus* by LaKDNet. A 24 MP RW2 takes about 10 and
  35 seconds on an RTX 4070 Ti SUPER; after that the sliders are immediate. The networks
  (271 and 71 MB) are downloaded the first time and run on your computer.
- **Presence:** dehaze (negative values add haze) and local contrast.
- **Detail:** Richardson–Lucy capture sharpening, and output sharpening with radius
  and threshold.
- **As in camera:** one click sets white balance and exposure as shot. A
  preference applies it to every RAW you open for the first time.

### Lens correction with lensfun profiles

<img src="docs/screenshots/lens.jpg" alt="Lens section of RawVibes: the lensfun profile of a Helios-44 58mm f/2 found automatically from a Lumix S9 RAW, with distortion, vignetting and chromatic aberration corrections" width="100%">

- **Profiles from the [lensfun](https://lensfun.github.io/) database**, found from
  the photo's camera, lens, focal length and aperture. Manual and vintage lenses
  work too: search the lens by name and type in the focal length and aperture.
- The profile corrects **distortion**, **vignetting** and **lateral chromatic
  aberration**, each with its own amount. The maths is a port of lensfun 0.3.4,
  checked against the library.
- **Manual corrections** on top of the profile: distortion, vignetting with
  midpoint, red/cyan and blue/yellow fringes, automatic CA, and purple and green
  defringe.

### Crop and straighten

- **Crop** with ratio presets (1:1, 5:4, 4:3, 3:2, 16:9, 21:9, 2.39:1, XPan 65:24,
  6:17 and their portrait versions). Draw the frame with the mouse, or drag its
  handles; the ratio holds at the edges of the photo.
- **Straighten** by angle or by dragging along the horizon.

### HDR

- **HDR rendition:** the highlights a RAW or log photo holds go up to the *Headroom*
  (1–3 stops above SDR white, Photo tab), with the same look: the grade and LUTs stay
  SDR, and the HDR only extends the highlights. The HDR exports carry it (see
  *Export the photo*).
- **HDR preview:** on an HDR screen, with HDR on in the system settings, the
  preview shows the HDR rendition. The GTK interface (Linux) hands it to the
  compositor as Rec.2100. The Qt interface (Linux, macOS, Windows) draws the photo on
  an HDR swapchain: HDR10 on Linux and Windows, extended-range (EDR) on macOS. The
  rest of the window stays SDR, so the controls never glare. The SwiftUI and Android apps
  show it too, on screens that have HDR.
- **Merge brackets to HDR** (main menu): two or more RAWs of one scene at different
  exposures become one DNG with their combined range, in the RAW domain before
  demosaic, as Lightroom and darktable do. The frames are aligned (handheld shots
  too), weighted by their noise, and a frame is left out where something moved. The
  DNG opens at the middle exposure and edits like any RAW.

### Grade: build the look

<img src="docs/screenshots/wheels.jpg" alt="Grade tab of RawVibes: primary colour wheels for shadows, midtones, highlights and the whole photo on an Icelandic sunset" width="100%">

- **Warmth and tone:** temperature and tint with CAT16 adaptation; exposure,
  contrast, highlights, shadows, whites and blacks in log space.
- **Colour:** saturation, vibrance, shadow and highlight saturation in OKLab /
  OKLCh, film-style subtractive saturation, and a channel mixer with a black &
  white mode.
- **Primary colour wheels:** lift, gamma, gain and offset, each with a luma control.
- **Selective colour** for eight hue bands, and **hue curves** (hue vs hue, hue vs
  saturation, luminance vs saturation).
- **Skin protection:** skin, from very fair to very dark, keeps its hue and saturation while the
  grade, the reference match and the LUTs change the colours around it, in the exported LUT too.
  A soft OKLCh qualifier, fitted to published measurements of human skin, finds it whatever the
  exposure, and can show what it found; *Evenness* brings blotchy reds and yellows together. In
  an AI *Skin* mask, what the network found is protected whatever its colour, stage lights included.
- **Curves:** master and R/G/B, monotone (Fritsch–Carlson) so they never overshoot.
- **Soft light.**
- **Reference match:** pick a photo whose colour you like and RawVibes fits the
  grade to it. On a RAW, *Camera JPEG* fits the grade to the JPEG the camera
  embedded, so you can start from the camera's own rendering.
- **Presets** save the whole grade; VibingLUT presets import as they are.

Each section has an eye toggle to switch it off for this photo, and `\` splits the
photo into before and after.

### AI masks: select the sky, the subject or people

<img src="docs/screenshots/qt-masks.jpg" alt="Masks tab of RawVibes (Qt interface): the sky of an Icelandic glacier lagoon selected by AI in one click and shown in red" width="100%">

The Masks tab (`Alt+3`) edits a part of the photo. Click *Sky*, *Subject*, *Background* or
*People* and AI finds it; *More* has faces, skin, hair, eyes, lips, clothes, vegetation,
water, buildings, mountains, ground, animals, vehicles and snow. What AI finds is marked
*AI* in the interface.

| Mask | Selects |
|---|---|
| AI: sky, people and 14 more | What [SAM 3](https://github.com/facebookresearch/sam3) finds, refined along the photo's edges, with a step of its own for sky through branches |
| AI: subject, background | What [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) mattes, fine hair included (on Android, [RMBG-1.4](https://huggingface.co/briaai/RMBG-1.4)) |
| Linear, radial | A gradient you drag on the photo |
| Brush | What you paint; *Follow edges* (`A`) keeps it on the colour under its centre |
| Tones, colour | A range of brightness, or the colours like the one you click |

- **Combine them:** add, subtract or intersect shapes in one mask, invert any of them,
  expand, contract and feather.
- **Every grading tool in every mask:** wheels, curves, selective colour, plus clarity,
  sharpness, deblurring, dehaze, noise and grain of its own.
- **Private:** the networks run on your GPU (NVIDIA, AMD or DirectML on Windows), on the
  Neural Engine and GPU of Apple silicon or, more slowly, on the CPU. No photo leaves the device.

<img src="docs/screenshots/masks.jpg" alt="Masks tab of RawVibes (GTK interface): a sheep selected as the subject by AI in one click, fleece edges included, and shown in red" width="100%">

### Film grain

Grain from a physical model of film (the Boolean model of
[Newson et al., 2017](https://doi.org/10.1111/cgf.13159)), not noise laid over the photo: it
follows the tones, and it is the same grain at any zoom. Start from a film (colour ISO 100
to a pushed 3200, black & white, medium format, Super 16) and set amount, size, roughness
and colour. It sits in the Photo tab with the **creative vignette**, so it never ends up in
a LUT.

### Try every LUT on your photo

Press `B` and every LUT in your folder is rendered on the photo you are editing, with search (`Ctrl+F`) and a folder filter. Click a LUT to add it after the grade;
stack as many as you want, each with its own intensity.

<img src="docs/screenshots/grade.jpg" alt="RawVibes editing a Lumix S9 RAW of the Salento coast: before/after split with a film LUT, histogram, and the LUT browser rendering every LUT on the photo" width="100%">

<img src="docs/screenshots/qt-grade.jpg" alt="The Qt interface of RawVibes rendering every LUT of the library on an Icelandic sunset, with the before/after split on the photo" width="100%">

### Check your work

- **Scopes:** histogram, waveform and vectorscope with a skin tone line (`K`). Pin
  them so they stay in view while you scroll the panel.
- **Clipping overlay** (`C`) for crushed blacks, clipped highlights and colours out
  of gamut.
- **Zoom** to fit or to 100 % (`Ctrl+1`), and pan by dragging.
- **Test chart** (`T`): grey ramps, a full hue sweep and the 24 ColorChecker
  patches, so a LUT that tints neutrals or bends skin tones shows at once.

<img src="docs/screenshots/chart.jpg" alt="RawVibes test chart with grey ramps, hue sweep and ColorChecker patches, a film LUT applied on one half of a before/after split" width="100%">

### Sort and sync a shoot

- **Filmstrip** of as many photos as you want, or a grid of them (`G`). Only the photos in
  sight are read, so a long strip weighs no more than a short one. Hide it when you want
  the whole window for the photo.
- **Star ratings** (`1`–`5`, `0` clears) and **colour labels** (`6` red, `7`
  yellow, `8` green, `9` blue, or purple from the bar under the photo), saved in
  the photo's sidecar. The filmstrip filter shows only the photos with enough stars
  or a given label.
- **Undo and redo** every edit of a photo (`Ctrl+Z`, `Ctrl+Shift+Z`).
- **Copy and paste edits** between photos (`Ctrl+Shift+C`, `Ctrl+Shift+V`), or
  paste them onto every photo in the filmstrip at once. Each photo keeps its own
  crop, stars, label and metadata.

### Metadata: title, keywords and copyright

<img src="docs/screenshots/metadata.jpg" alt="Metadata tab of RawVibes: camera, lens and exposure read from the RAW, with editable title, caption, keywords, creator, copyright and location" width="100%">

The Metadata tab (`Alt+4`) shows what the camera recorded (camera, lens, exposure,
focal length, date, GPS) and lets you write a **title**, **caption**, **keywords**,
**creator**, **copyright** and **location** for each photo.

In Preferences, set your name, email and website once, and a copyright line such as
`© {year} {creator}`. They fill every photo that has none. You also choose how
much metadata an export carries:

| Export metadata | What the file carries |
|---|---|
| All | Everything, GPS and serial numbers included |
| Essential (default) | Camera, lens, exposure, date, your text fields. No GPS, no serial numbers |
| Copyright only | Creator, copyright and contact |
| None | No metadata |

### Export the photo

<img src="docs/screenshots/export.jpg" alt="Export Photo dialog of RawVibes: JPEG at quality 90, 6000 × 3375 px, about 2.1 MB, with batch export of every photo in the filmstrip" width="100%">

`Ctrl+E` exports the full resolution of the crop with every edit. The SDR formats are
sRGB with an embedded ICC profile. The HDR formats carry an HDR rendition of the same
look: the highlights a RAW or log photo holds go up to the *HDR headroom* (1–3 stops)
above SDR white, while the grade and LUTs stay as you see them.

| Format | For |
|---|---|
| JPEG, 8-bit | Sharing. Dithered, so skies don't band. |
| JPEG HDR | Phones and browsers. An Ultra HDR JPEG with an ISO 21496-1 gain map: HDR screens show the brighter highlights, every other viewer shows the normal JPEG. |
| JPEG XL HDR | Small HDR files, Rec.2100 PQ (libjxl). Viewers tone-map it for SDR screens. |
| AVIF HDR | HDR on the web, Rec.2100 PQ, 10-bit (libavif with libaom). |
| PNG HDR, 16-bit | Lossless HDR, Rec.2100 PQ (cICP). |
| PNG, 16-bit | Lossless archive. |
| TIFF, 16-bit | Print, or more editing in another app. |

The dialog shows the expected file size as you change the format, quality or headroom
(the gain map included). Every format except TIFF carries EXIF and XMP metadata (title,
keywords, rights), so Lightroom, digiKam and photo sites read them. The file is written to a temporary copy first,
so stopping an export leaves the old file untouched.

**Batch export:** switch on *All photos in the filmstrip* and choose a folder.
Each photo the filmstrip shows (filter included) is exported with its own edits,
as `<name>_edit.jpg`. The suffix is a preference.

### Create a LUT from a photo

Grade the photo, then press `Ctrl+Shift+E` to export the Grade tab, LUTs included,
as a 33³ `.cube`. The export menu has the other sizes and formats:

| Target | Format | Size |
|---|---|---|
| Cameras, monitors, recorders, OBS | `.cube` | 33³ |
| Grading and editing (Resolve, Premiere, Final Cut, Nuke…) | `.cube` | 65³ |
| Maximum precision | `.cube` | 129³ |
| Panasonic VariCam / Lumix (native format) | `.vlt` | 17³ |
| Photo editors, GIMP, ImageMagick, ffmpeg `haldclut` | HALD CLUT `.png` (16-bit) | 64³ |
| Identity HALD for external tools | HALD `.png` | 64³ |

**Everything in the Grade tab goes into the LUT, and nothing else does**, in every interface:
desktop, tablet and phone. To build a LUT, work in the Grade tab alone. A LUT maps one
colour to another and knows nothing of where a pixel is or what surrounds it, so noise
reduction, sharpening, lens corrections, crop, vignette and grain are in the Photo tab, and
masks stay with their photo. The one Photo setting that matters to a LUT is the *input
profile*: it is the signal the LUT expects.

### LUT Lab: combine LUTs and convert them between log profiles

<img src="docs/screenshots/lab.jpg" alt="RawVibes LUT Lab converting a Rec.709 film-look LUT so it can be loaded on a Panasonic camera shooting V-Log" width="100%">

- **Chain** LUTs one after another, or **mix** them as a weighted average in OKLab,
  each with its own intensity.
- **Retarget a LUT to another camera profile.** Tell the Lab which profile a LUT
  was made for and which signal you will load it on. The conversion uses the
  manufacturers' log curves and gamut matrices. Use Fujifilm's F-Log2 C film
  simulation LUTs on a Panasonic in V-Log, turn a V-Log to Rec.709 LUT into one
  for S-Log3 or C-Log3, and back.
- The source profile is detected from vendor file names such as
  `FLog2C_to_ETERNA…`, and a plain-language line says what the exported LUT will do.

---

## Supported cameras and profiles

**RAW in:** every format [rawler](https://crates.io/crates/rawler) decodes: Panasonic
RW2 and RAW, Canon CR3, CR2 and CRW, Nikon NEF and NRW, Sony ARW, SR2 and SRF,
Fujifilm RAF (X-Trans too), Olympus / OM System ORF, Pentax PEF, Samsung SRW, Leica
RWL, Hasselblad 3FR and FFF, Phase One IIQ, Sigma X3F, Kodak, Minolta, Mamiya, Leaf,
Epson and ARRI files, and DNG from any camera or phone. Monochrome sensors open too.
The Lumix S9 is tuned and tested first. JPEG, PNG, TIFF and WebP open with the
Grade, LUT and crop tools.

**Log profiles** for grading, LUT export and LUT conversion:

| Maker | Profile |
|---|---|
| Any camera | Standard · Rec.709 (Photo Styles such as Standard, Vivid, Natural…) |
| Panasonic | V-Log |
| Sony | S-Log3 · S-Gamut3.Cine, S-Log3 · S-Gamut3 |
| Canon | C-Log3 |
| Fujifilm | F-Log, F-Log2, F-Log2 C |
| Nikon | N-Log |
| ARRI | LogC3 (EI 800), LogC4 |
| Blackmagic | Film Gen 5 |
| DJI | D-Log |
| RED | Log3G10 |
| Apple | Apple Log |

### Using a LUT on a Lumix (S9, S5 II, GH7…)

Export the **33³ `.cube`** (or **17³ `.vlt`**), copy it to the SD card, and load it
as a *Real Time LUT* from the camera menu. Lumix cameras apply a LUT on top of any
Photo Style, so a look graded on the *Standard* profile works on Standard, Vivid
and the others as well as on V-Log.

---

## How it works

1. **Pick the photos:** choose a folder and select the ones to edit, or drag them in, or
   choose *Open With → RawVibes* in your file manager.
2. **Develop it** in the Photo tab: white balance, exposure, noise, detail, lens,
   crop.
3. **Grade it** in the Grade tab: tone, colour, curves, LUTs from your library.
   Check the scopes and the before/after split.
4. **Mask** what needs its own edit in the Masks tab: the sky, the subject, a face.
5. **Export** the photo with `Ctrl+E`, the look as a LUT with `Ctrl+Shift+E`, or
   both.

---

## Under the hood

- **Linear Rec.2020 pipeline.** The RAW is developed in scene-linear Rec.2020
  through the camera matrix and gamut-compressed only at the output encode. A
  neutral, hue-preserving view transform maps it to the display.
- **Exact LUT bake.** The grade is evaluated directly at every lattice point. The
  GPU preview and the CPU reference are tested against each other, and a 65³ bake
  is checked against the direct grade.
- **HDR without a second grade.** The HDR rendition is the SDR view transform's
  extended Reinhard shoulder with its peak raised to the headroom; at 0 stops it is
  the SDR curve bit for bit. Its ratio to the SDR curve, taken on the scene before
  the grade, is one gain per pixel applied over the graded SDR, so hue and look
  hold. PQ files place SDR white at 203 cd/m² (ITU-R BT.2408) and carry their
  content light level. The GTK preview goes to the compositor as Rec.2100 linear; the
  Qt preview goes to an HDR swapchain as Rec.2100 PQ (HDR10) or as scRGB (macOS EDR),
  SDR white at the level the system sets.
- **Bracket merge in the RAW domain:** exposure ratios measured from the data,
  coarse-to-fine alignment, inverse-variance weights from each sensor's
  Poisson–Gaussian noise (Granados et al. 2010) and per-block ghost rejection, to
  a float DNG.
- **Tetrahedral interpolation** wherever a LUT is applied, on the GPU and the CPU.
- **CAT16** white balance, **OKLab / OKLCh** colour work, a C¹-continuous gamut fit
  and **Fritsch–Carlson** monotone curves.
- **Slider audit.** A test sweeps every grade and development slider and every
  curve over its full range on images with a known answer: identity at neutral,
  monotone, no dead zones, balanced around zero, finite output.
- **Separate engine.** `rawvibes-core` has no UI dependency: the GTK, Qt,
  SwiftUI and Android interfaces all sit on it, and another front end (a CLI, a plug-in) can too.

```
core/    rawvibes-core: RAW development, colour science, profiles, lens corrections, metadata, LUT I/O, GPU engine (wgpu + WGSL), AI denoise and masks, film grain
gtk/     rawvibes: GTK4 / libadwaita desktop app (Relm4)
android/ Material 3 Expressive app for phones and tablets (Jetpack Compose), on the same editor
swift/   SwiftUI app for macOS and iPad, on the same editor
shell/   the editor behind the Qt, SwiftUI and Android apps
ffi/     its C interface, for Swift
qt/      rawvibes-qt: Qt 6 / QML desktop app (cxx-qt), with the HDR swapchain preview
models/  RawNIND denoise weights (fetched with `make models`), SAM 3's prompts
po/      translations (gettext)
tools/   lensfun database converter, model converter
```

---

## Install

Every push to `master` builds the Arch Linux packages, the macOS disk images, the
Windows installer and the Android APK, and publishes them in the
[latest release](https://github.com/NicoNex/RawVibes/releases/latest). Once
installed, RawVibes shows up under *Open With* when you right-click a photo or a RAW.

### Arch Linux

One package per interface, each complete: `rawvibes` (GTK) or `rawvibes-qt` (Qt).
They carry the same data, so install one of the two.

```sh
make arch                       # rawvibes (GTK), built from the committed HEAD
sudo pacman -U packaging/arch/rawvibes-0*.pkg.tar.zst

make arch-qt                    # or rawvibes-qt (Qt)
sudo pacman -U packaging/arch/rawvibes-qt-*.pkg.tar.zst
```

### From source (any Linux)

You need Rust (stable), GTK ≥ 4.20, libadwaita ≥ 1.9, libjxl, gettext and a Vulkan
driver; cmake and nasm build the bundled AVIF encoder (libavif with libaom). Lens
profiles need the lensfun database (`lensfun` package) at build time. The AI masks need
ONNX Runtime ≥ 1.24 (`libonnxruntime`) and `curl` when they run: on Arch, `onnxruntime-cuda`
for NVIDIA GPUs, `onnxruntime-rocm` for AMD ones, `onnxruntime-cpu` for neither (slow).

```sh
make models                     # fetch and convert the AI denoise weights (curl, unzip, python3 + onnx, numpy)
make run FILE=photo.RW2         # GTK, debug build, optionally open a photo
make run-qt FILE=photo.RW2      # Qt, optimised build (run-qt-debug for a debug one)
make release                    # optimised build
sudo make install               # GTK to /usr/local; use PREFIX=~/.local for a user install
sudo make install-data install-qt   # the Qt interface
```

The Qt interface needs Qt ≥ 6.7 (`qt6-base`, `qt6-declarative`, `qt6-svg`); the
HDR preview needs a Vulkan driver with an HDR swapchain and a compositor with HDR on.

Other targets: `make test`, `make check` (format, clippy and tests), `make pot`
(refresh translations), `make clean`.

### macOS (Apple silicon)

Open `rawvibes-qt-*.dmg`, drag the app to Applications, and follow its `README.txt`:
the app is not signed with an Apple Developer ID, so you clear the quarantine flag
once with `xattr -cr /Applications/RawVibes-Qt.app`. To build it yourself, install
`qtdeclarative qtsvg librsvg jpeg-xl cmake nasm gettext lensfun` with Homebrew and run `make dmg-qt`.
ONNX Runtime is downloaded into the bundle. For the GTK interface, add `gtk4 libadwaita adwaita-icon-theme dylibbundler` and run
`make dmg`.

### Windows (x64)

Run `rawvibes-qt-*-windows-setup.exe`, then open RawVibes from the Start menu. The
installer is not signed: if SmartScreen stops it, choose *More info*, then
*Run anyway*. For the HDR preview, switch on *Use HDR* in
*Settings → System → Display*. To build it yourself, open an
[MSYS2](https://www.msys2.org/) UCRT64 shell, install Rust, Qt 6 (base,
declarative, svg, tools), libjxl, gettext, lensfun, cmake and nasm, plus
[Inno Setup](https://jrsoftware.org/isinfo.php), and run `make setup-qt`; it downloads
ONNX Runtime and DirectML into the installer.

### iPad and macOS: the SwiftUI app

On a Mac, open `rawvibes-swift-*.dmg` from the latest release and follow the steps above,
with `/Applications/RawVibes.app`. It needs macOS 27.2. To build it, install Xcode and
`xcodegen` and run `make swift`. For the iPad, run `xcodegen generate` in `swift/`, open
`RawVibes.xcodeproj` and run it on your device (iPadOS 27 or later).

### Android (9 or later, arm64)

Download `rawvibes-*-android-arm64.apk` from the
[latest release](https://github.com/NicoNex/RawVibes/releases/latest) on the phone or tablet and
open it; Android asks you to allow installing from that app. It needs Vulkan. From source, with the
Android SDK and NDK and `cargo-ndk`:

```sh
make install-android        # the release APK, built and installed over adb
make install-android-debug  # the debug one
```

The app opens RAW files and photos from other apps, and imports the LUTs shared with it, zipped
or not, as Lumix Lab does. The AI networks for masks and deblurring are downloaded when first
needed and run on the phone; SAM 3's takes some 2.5 GB of memory.

---

## Keyboard shortcuts

| Action | Shortcut |
|---|---|
| Open photo (choosing photos: open a folder) | `Ctrl+O` |
| Back to choosing photos | `Ctrl+B` |
| Edit the selected photos | `Ctrl+Enter` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Copy / paste edits | `Ctrl+Shift+C` / `Ctrl+Shift+V` |
| Stars / colour label | `0`–`5` / `6`–`9` |
| Photo / Grade / Masks / Metadata / LUT Lab | `Alt+1` / `Alt+2` / `Alt+3` / `Alt+4` / `Alt+5` |
| Before / after split | `\` |
| Browse LUTs on the photo / search them | `B` / `Ctrl+F` |
| Edit crop | `R` |
| Masks: show the overlay / brush follows edges / brush size | `O` / `A` / `[` `]` |
| Zoom to fit / 100 % | `Ctrl+0` / `Ctrl+1` |
| Show clipping | `C` |
| Skin tone line | `K` |
| Grid of all photos | `G` |
| Test chart | `T` |
| Save preset | `Ctrl+S` |
| Export photo | `Ctrl+E` |
| Export LUT (33³ `.cube`) | `Ctrl+Shift+E` |
| Fullscreen | `F11` |
| Preferences | `Ctrl+,` |
| All shortcuts | `Ctrl+?` |

---

## Roadmap

- Perspective correction, guided by lines you draw on the photo.

## Translations

The interface is in English, with an Italian translation. Translations use
gettext: copy `po/rawvibes.pot` to `po/<language>.po`, translate it, and `make`
picks it up. Pull requests for new languages are welcome.

## FAQ

**Does it run on Windows?**
Yes, with the Qt interface: download the Windows installer from the latest release.

**Is there a free RAW editor for Android?**
RawVibes is one, for phones and tablets. It opens the RAW files of your camera and has the same
development, colour wheels, curves, masks and HDR and LUT export as the desktop apps.

**Is RawVibes a free alternative to Lightroom?**
For developing and grading single photos and shoots, yes: RAW development, lens
corrections, AI masks, colour grading, ratings, metadata and batch export. It has no photo
catalogue or cloud sync; your photos stay in your folders.

**Which cameras does it support?**
Every camera rawler decodes. Development is tuned on the Lumix S9 first; if your
RAW opens with odd colours, please open an issue with a sample file.

**How do I make a LUT from a photo?**
Grade the photo in the Grade tab and press `Ctrl+Shift+E`. You get a 33³ `.cube`
that cameras, monitors, DaVinci Resolve and Premiere load. The export menu has 65³
and 129³ `.cube`, Panasonic `.vlt` and HALD CLUT `.png`.

**Will the exported LUT look like the Grade tab?**
Yes, within the precision of the lattice size you choose. The preview and the
export run the same code, and the LUT leaves out the Photo-tab tools a LUT cannot
reproduce.

**Can I use a Fujifilm film simulation LUT on a Sony or Panasonic?**
Yes. LUT Lab converts a LUT from the log profile it was made for (F-Log2 C, for
example) to the one your camera records (V-Log, S-Log3, C-Log3 and the others in
the table above).

**Can I export HDR photos?**
Yes. With an HDR export format, the highlights of a RAW or log photo go up to 3
stops above SDR white. Choose *JPEG HDR* for phones and browsers: SDR screens show
the normal JPEG. Choose *JPEG XL*, *AVIF* or *PNG HDR* for Rec.2100 PQ. On an HDR
screen, with HDR switched on in the system settings, the preview shows the HDR rendition too.

**Does the AI denoise send my photos anywhere?**
No. The model ships with the app and runs on your GPU.

**Is there a Linux photo editor with AI sky and subject masks?**
RawVibes is one. It selects the sky, the subject, people, skin, hair, vegetation and more
in one click, on Linux, Windows, macOS and Android, free and without an account or a subscription.

**Do the AI masks send my photos anywhere?**
No. The app downloads the networks once, when a mask first needs them (471 MB for the
subject, or 88 MB on Android, and 1 GB for the sky, people and the rest), and runs them on
your device.

**Does exporting leak my location?**
Not by default. The *Essential* metadata setting leaves out GPS and serial
numbers; only *All* includes them.

**Does it need a powerful GPU?**
Any Vulkan-capable GPU runs the editor. AI denoise is much faster on a discrete
GPU.

**Is it free?**
Yes. RawVibes is free software under the GPL-3.0. The RawNIND weights are
GPL-3.0 / CC-BY-4.0, BiRefNet's are MIT and SAM 3's, downloaded apart, are under Meta's
SAM License; the Android app downloads RMBG-1.4 instead of BiRefNet, whose BRIA licence is
for non-commercial use only (see [models/README.md](models/README.md)); the lensfun
database is CC-BY-SA 3.0 (see [LENSFUN.md](LENSFUN.md)).

## License

[GPL-3.0-or-later](LICENSE).
