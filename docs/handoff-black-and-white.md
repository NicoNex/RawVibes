# Handoff: the "Black & white" section

Done in every app: SwiftUI (`BlackAndWhite`, `Mixer` and `GradeTools` in `swift/RawVibes/Editor/GradeTools.swift`), Qt
(`BlackAndWhite.qml`, `Mixer.qml`, `GradeTools.qml`), GTK (`build_mixer` and `show_mono` in `gtk/src/main.rs`) and Android
(`Tools.kt`, `Controls.kt`). No change to the core or the sidecar, and the shell has all it needs: black & white was there already, as a
switch hidden in the Channel mixer, which is closed by default.

## Design

1. **A section of its own, "Black & white"**, open by default, in the Grade tab under Primaries: after the colour wheels,
   before Colour. Not on the Masks tab: a mask has no black & white (`core/src/masks.rs`).
2. Switched off, it shows only its switch. Switched on, in this order:
   - six round swatches: No filter and the five filters below. The one whose weights are set is ringed; none is, once a
     slider has moved away from them;
   - the Red, Green and Blue sliders, −200…200, neutral at the luminance weights;
   - "Preserve luminance", the same switch as the Channel mixer's;
   - two captions (below).
3. **The Channel mixer keeps only the colour mix**: its switch for black & white goes. "Preserve luminance" stays in both.
4. **While the photo is grey, what acts only on colour is dimmed and disabled**: the Colour, Selective colour, Hue curves and
   Skin protection sections, and Subtractive saturation and Colour density in Film colour (Soft light still works). On the
   Masks tab too. The Channel mixer is disabled whenever the switch is on; a mask's, only while the photo is grey.
   Warmth and the reference match stay: they come before the conversion and change the greys. Curves and wheels stay too:
   they come after it, and tone the photo.

## The eye

The engine has one part for both (`g:Mixer`, `Stage::Mixer`), so the two sections must not both show its eye: with the switch
on it is on Black & white, otherwise on the Channel mixer. Switched off by its eye, the photo is in colour again, so the
colour tools come back. Switching black & white on also switches that eye back on, or the photo would stay in colour: the
shell does it (`Msg::MixerMono`), GTK has to. Whether the photo is grey now is the state `grey`; GTK works it out: `mixer_mono > 0.5` and `Off::Grade(Stage::Mixer)` not in `off`.

## Filters

Weights of red, green and blue in percent. Each set adds up to 100, so a grey stays as bright, with or without "Preserve
luminance".

| Filter | Swatch | Red | Green | Blue |
|---|---|---|---|---|
| No filter | `#8a8a8a` | 21.3 | 71.5 | 7.2 |
| Yellow | `#f4dc4e` | 34 | 66 | 0 |
| Orange | `#ff9f3b` | 50 | 50 | 0 |
| Red | `#e5534b` | 100 | 0 | 0 |
| Green | `#57c46a` | 0 | 100 | 0 |
| Blue | `#5b8def` | 0 | 0 | 100 |

The engine keeps the distance from the luminance weights, not the weight: `v = weight − base`, with
The table is `MONO_FILTERS` in `core/src/grade.rs`, published as the constant `monoFilters` (name, swatch, weights); `base`
is the weights of its first row, "No filter". A filter is set when all three are within 0.05.

## Commands and state

- `mixerMono {on}`; state `mixerMono`, and `grey` while it is in effect.
- `mixer {i, v}` with `i` 9, 10, 11 for red, green, blue; state `mixer[9…11]`. A filter sends all three.
- `mixerFree {on}` is the opposite of "Preserve luminance"; state `mixerFree`.

GTK does not go through the shell: the same are `Params::mixer_mono`, `mono_mix` and `mixer_free`, by `Msg::Mixer` and the
messages beside it.

## Strings

All are in `po/` already, with their Italian: "Black & white", "No filter" (Nessun filtro), "Yellow" (Giallo), "Orange"
(Arancione), "Red", "Green", "Blue", "Preserve luminance", and the captions:

- "Like a colour filter on black & white film: more red brightens skin and darkens skies."
- "The tools that only change colours are off. To tone the photo, use the colour wheels or the red, green and blue curves."

## Checking it

- A photo with a blue sky: Red makes it much darker, Blue nearly white.
- The ring follows the filter tapped, goes when a slider moves, and comes back with undo.
- Saturation and the others listed do not answer while grey, and keep their values for when the switch goes off.
- The section's eye gives the colours back, and the colour tools with them.
- A wheel dragged towards orange tones the greys.
- Every control disabled is also unreachable by keyboard and by touch, not only dimmed.
