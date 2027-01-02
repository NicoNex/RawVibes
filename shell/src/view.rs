//! What QML shows, as one JSON document: the editor's state in the words and numbers the controls need.

use rawvibes_core::crop::PRESETS;
use rawvibes_core::develop::{KELVIN, WB_PRESETS};
use rawvibes_core::export::PhotoFormat;
use rawvibes_core::gpu::{AiMasks, Deblur};
use rawvibes_core::grade::{BAND_HUE_RANGE, BAND_HUES};
use rawvibes_core::grain::Film;
use rawvibes_core::lab::{Blend, oklch_to_srgb};
use rawvibes_core::library;
use rawvibes_core::masks::{Concept, Grip, Kind, Mask, Mode, PartField, TINTS, Target, concepts};
use rawvibes_core::meta::{self, Policy, RawMetadata};
use rawvibes_core::profiles::Profile;
use rawvibes_core::segment::Model;
use rawvibes_core::sidecar::{Label, Meta};
use serde_json::{Value, json};

use crate::app::command::off_key;
use crate::app::{App, LabKind, LabLayer, LensStatus};
use crate::gettext;
use crate::i18n::gettext;

/// What never changes while RawVibes runs: names, colours, choices. Published once, so the
/// models QML builds from it keep their identity.
pub fn constants() -> Value {
    let profiles: Vec<Value> = Profile::ALL.iter().map(|p| json!({ "key": p, "name": p.name() })).collect();
    let formats: Vec<Value> = PhotoFormat::ALL
        .iter()
        .map(|&f| json!({ "tag": f.tag(), "name": format_label(f), "hdr": f.hdr(), "lossy": f.lossy() }))
        .collect();
    let policies: Vec<Value> = Policy::ALL
        .iter()
        .map(|&p| json!({ "tag": p.tag(), "name": policy_name(p), "hint": policy_hint(p) }))
        .collect();
    json!({
        "debug": std::env::var_os("RAWVIBES_DEBUG").is_some(),
        "labels": Label::ALL.iter().map(|&l| json!({ "key": l, "name": label_name(l), "colour": label_colour(l) })).collect::<Vec<_>>(),
        "rollFilters": roll_filters(),
        "bandNames": band_names(),
        "bands": band_colours(),
        "hueStrip": hue_strip(),
        "monoFilters": mono_filters(),
        "profiles": profiles,
        "profileNames": Profile::ALL.iter().map(|p| p.name()).collect::<Vec<_>>(),
        "kelvinRange": KELVIN,
        "wbPresets": wb_presets(),
        "detailDefaults": rawvibes_core::develop::Detail::default(),
        "ratios": PRESETS.iter().map(|(n, _)| gettext(n)).collect::<Vec<_>>(),
        "blendHint": [chain_hint(), mix_hint()],
        "formats": formats,
        "formatNames": PhotoFormat::ALL.iter().map(|&f| format_label(f)).collect::<Vec<_>>(),
        "policies": policies,
        "policyNames": Policy::ALL.iter().map(|&p| policy_name(p)).collect::<Vec<_>>(),
        "libraryKinds": library::Kind::ALL.map(|k| json!({ "key": k, "name": library_kind(k) })),
        "librarySorts": library::Sort::ALL.map(|s| json!({ "key": s, "name": library_sort(s) })),
        "maskKinds": Kind::ALL.map(kind),
        "maskAi": Concept::ALL.map(|c| kind(Kind::Ai(c))),
        "maskAiMain": Concept::MAIN,
        "maskModes": Mode::ALL.map(|m| json!({ "key": m, "name": mode_name(m), "icon": m.icon() })),
        "maskTints": TINTS.map(|c| {
            let [r, g, b] = c.map(|v| (v * 255.0).round() as u8);
            format!("#{r:02x}{g:02x}{b:02x}")
        }),
        "films": std::iter::once(gettext("No grain")).chain(Film::ALL.map(film_name)).chain([gettext("Custom")]).collect::<Vec<_>>(),
        "brushSize": rawvibes_core::masks::Editor::default().brush.size(),
        "qualities": [gettext("Automatic"), gettext("Fast"), gettext("Balanced"), gettext("Best")],
        // Per curve channel: its no-change curve, and whether its ends wrap (hue).
        "curveNeutral": (0..rawvibes_core::grade::CURVES).map(rawvibes_core::grade::neutral_curve).collect::<Vec<_>>(),
        "curvePeriodic": (0..rawvibes_core::grade::CURVES).map(rawvibes_core::grade::is_periodic).collect::<Vec<_>>(),
    })
}

/// The LUT browser's cards: apart from the state, which every slider tick publishes, as they run to thousands.
pub fn gallery(app: &App) -> Value {
    let cards = app.luts.iter().map(|l| {
        let place = if l.group.is_empty() { String::new() } else { format!("{} · ", l.group) };
        json!({
            "title": l.title,
            "badge": l.format.badge(),
            "tip": format!("{place}{} · {} {}³", l.title, l.format.badge(), l.size),
            "shown": app.gallery_shows(l),
        })
    });
    Value::Array(cards.collect())
}

fn library_kind(k: library::Kind) -> String {
    match k {
        library::Kind::All => gettext("All photos"),
        library::Kind::Raw => gettext("RAW only"),
        library::Kind::Other => gettext("JPEG and others"),
    }
}

fn library_sort(s: library::Sort) -> String {
    match s {
        library::Sort::Name => gettext("Name"),
        library::Sort::Taken => gettext("Date taken"),
        library::Sort::Modified => gettext("Date modified"),
        library::Sort::Rating => gettext("Stars"),
        library::Sort::Type => gettext("Type"),
        library::Sort::Size => gettext("Size"),
    }
}

/// The library but for its photos, which run to thousands.
pub fn library(app: &App) -> Value {
    let l = &app.library;
    let folder = |d: &std::path::PathBuf| json!({ "name": library::name(d), "path": d });
    let picked: Vec<usize> = l.picked().iter().enumerate().filter(|p| *p.1).map(|p| p.0).collect();
    let chosen = l.chosen().len();
    let last = l.dir.is_none().then(|| crate::settings::folder(crate::settings::LIBRARY_FOLDER)).flatten();
    json!({
        "dir": l.dir,
        "crumbs": l.crumbs().iter().map(folder).collect::<Vec<_>>(),
        "folders": l.folders.iter().map(folder).collect::<Vec<_>>(),
        "order": l.order,
        "picked": picked,
        "selected": l.selected.len(),
        "chosen": chosen,
        "editLabel": match chosen {
            0 => gettext("Edit"),
            1 => gettext("Edit 1 photo"),
            n => gettext!("Edit {} photos", n),
        },
        "count": match l.selected.len() {
            0 => gettext!("{} photos", l.len()),
            n => gettext!("{} photos, {} selected", l.len(), n),
        },
        "large": l.preview.and_then(|i| {
            let e = l.photo(i)?;
            let picked = l.selected.contains(&e.path);
            Some(json!({ "at": i, "id": e.id, "name": e.name(), "rating": e.rating, "picked": picked, "shot": l.shot(e) }))
        }),
        "loading": l.loading,
        "error": l.error,
        "reveal": app.library_reveal,
        "last": last.map(|d| json!({ "label": gettext!("Open “{}”", library::name(&d)), "path": d })),
        "session": (app.session > 0).then(|| gettext!("Last session: {} photos", app.session)),
    })
}

pub fn library_photos(app: &App) -> Value {
    let photos =
        app.library.shown().map(|e| json!({ "id": e.id, "name": e.name(), "rating": e.rating, "format": e.format() }));
    Value::Array(photos.collect())
}

/// The filmstrip's cards: apart from the state, as the LUT browser's.
pub fn roll(app: &App) -> Value {
    let cards = app.roll.iter().enumerate().map(|(i, it)| {
        json!({
            "name": crate::app::file_label(&it.path),
            "rating": it.rating,
            "label": it.label,
            "id": it.id,
            "active": app.active == Some(i),
            "shown": app.shows(it.rating, it.label),
        })
    });
    Value::Array(cards.collect())
}

pub fn state(app: &App) -> Value {
    let p = *app.look().0;
    let wheels: Vec<Value> =
        [p.lift, p.gamma, p.gain, p.offset].iter().map(|w| json!({ "x": w[0], "y": w[1], "luma": w[2] })).collect();
    let mixer: Vec<f32> = p.mixer.iter().chain(&p.mono_mix).copied().collect();
    let b = app.band;
    let (curves, samples) = app.curves_view();
    let groups: Vec<String> = std::iter::once(gettext("All folders"))
        .chain(app.group_names.iter().map(|g| if g.is_empty() { gettext("Main folder") } else { g.clone() }))
        .collect();
    let group = app.group.as_ref().and_then(|g| app.group_names.iter().position(|n| n == g)).map_or(0, |i| i + 1);
    let camera = app.camera_meta();
    let raw = app.camera().is_some();
    let e = &app.ui.export;
    let policy = app.prefs.policy;
    let defaults = &app.prefs.author;
    json!({
        "tab": app.ui.tab,
        "library": app.ui.library,
        "title": app.path.as_deref().map(crate::app::file_label).unwrap_or_else(|| "RawVibes".into()),
        "photoInfo": photo_info(camera),
        "canvas": app.ui.canvas,
        "photoRect": app.photo_rect(),
        "baseRect": app.base_rect(),
        "hasSource": app.has_source(),
        "hasPhoto": app.path.is_some(),
        "raw": raw,
        "chart": app.show_chart,
        "compare": app.compare,
        "split": app.split,
        "overlay": app.overlay,
        "skin": app.ui.skin,
        "skinShow": app.skin_shown(),
        "picker": app.ui.picker,
        "zoomed": app.zoom.is_some(),
        "zoomPercent": app.zoom_percent().round(),
        "undo": app.can_undo(),
        "redo": app.can_redo(),
        "clipboard": app.clipboard.is_some(),
        "rating": app.rating,
        "label": app.label,
        "labelName": label_name(app.label),
        "rollFilter": app.ui.roll_filter,
        "grid": app.ui.grid,
        // Grade
        "params": p,
        "film": Film::index(&app.grade.params),
        "wheels": wheels,
        "band": b,
        "hue": [p.hue_shift[b], p.hue_sat[b], p.hue_lum[b]],
        "curves": curves,
        "samples": samples,
        "mixer": mixer,
        // The photo's: a mask has no black & white.
        "mixerMono": app.grade.params.mixer_mono > 0.5,
        "grey": app.grey(),
        "mixerWorks": app.mixer_works(),
        "mixerFree": app.grade.params.mixer_free > 0.5,
        "matching": app.ui.matching,
        "matchName": app.ui.match_name,
        "matchFile": app.match_file(),
        "matchAmount": p.match_amount,
        "off": app.off.iter().map(|&o| off_key(o)).collect::<Vec<_>>(),
        "profileIndex": Profile::ALL.iter().position(|&q| q == app.profile).unwrap_or(0),
        "profileName": app.profile.name(),
        "sourceProfileName": app.source_profile().name(),
        "profileHint": profile_hint(app.profile),
        "hdrPreview": app.hdr_preview,
        "headroom": app.headroom,
        // Develop
        "develop": {
            "kelvin": app.kelvin_tint().map_or(5500.0, |kt| kt[0]),
            "tint": app.kelvin_tint().map_or(0.0, |kt| kt[1]),
            // The white balance's neutral: the camera's, not a fixed daylight.
            "asShot": app.camera().map_or([5500.0, 0.0], |c| c.as_shot_kelvin_tint()),
            "exposure": app.develop.exposure,
            "wbRow": app.wb_row(),
            "detail": app.develop.detail,
            "nrAi": app.develop.detail.nr_ai,
            "caCorrect": app.develop.detail.ca_correct,
            "lensTca": app.develop.detail.lens_tca,
            "aiBusy": app.ui.ai_busy,
            "aiFraction": app.ui.ai_fraction,
            "aiMsg": if app.develop.detail.nr_ai { app.ui.ai_msg.clone() } else { None },
            "deblur": deblur(app),
            "deblurReady": matches!(app.deblur, Deblur::Ready),
            "lensStatus": app.ui.lens_status.as_ref().map(lens_label).unwrap_or_default(),
            "lensFocal": app.ui.lens_focal,
            "lensAperture": app.ui.lens_aperture,
            "lensAsked": app.ui.lens_asked,
            "lensProfile": app.has_lens_profile(),
            "lensResults": app.ui.lens_results.iter().map(|(m, n)| json!({ "maker": m, "model": n })).collect::<Vec<_>>(),
        },
        "quality": crate::app::PreviewQuality::ALL.iter().position(|&q| q == app.quality).unwrap_or(0),
        "refine": app.refine,
        "asInCameraOnOpen": app.prefs.as_in_camera,
        "models": app.models.iter().map(|(m, bytes)| {
            let i = Model::ALL.iter().position(|a| a == m);
            json!({ "i": i, "name": m.name(), "bytes": bytes, "deblurs": m.deblurs() })
        }).collect::<Vec<_>>(),
        // Crop
        "crop": {
            "rect": app.crop.rect,
            "angle": app.crop.angle,
            "editing": app.editing.is_some(),
            "levelling": app.levelling,
            "ratio": app.ratio_row,
            "swappable": matches!(app.ratio, rawvibes_core::crop::Ratio::Fixed(a, b) if a != b),
        },
        "masks": masks(app),
        // Looks and LUT Lab
        "looks": layers(&app.looks),
        "lookBlend": app.look_blend,
        "flashLook": app.ui.flash_look,
        "lab": layers(&app.lab_layers),
        "labBlend": app.lab_blend,
        "labInput": app.lab_input,
        "labSummary": summary(&app.lab_layers, app.lab_blend, app.lab_input),
        "browsing": app.browsing,
        "groups": groups,
        "groupIndex": group,
        "selected": app.selected,
        "candidate": app.candidate.as_ref().map(|c| c.0),
        "lutFolder": app.prefs.lut_folder,
        "presets": app.ui.presets.iter().map(|(n, p)| json!({ "name": n, "path": p })).collect::<Vec<_>>(),
        // Photo export
        "export": {
            "open": e.open,
            "format": e.format.unwrap_or(PhotoFormat::Jpeg).tag(),
            "quality": e.quality,
            "all": e.all,
            "roll": e.roll,
            "size": gettext!("{} × {} px", e.size.0, e.size.1),
            "headroom": gettext!("{} stops above SDR white · set in the Photo tab", format!("{:.1}", app.headroom)),
            "allSubtitle": gettext!("{} photos, each with its own edits, into a folder", e.roll),
            "estimate": e.estimate,
            "busy": e.busy,
            "progress": e.progress,
            "step": e.step,
        },
        // Metadata
        "meta": meta_view(&app.meta, defaults),
        "metaGen": app.meta_gen,
        "camera": camera_card(camera),
        "policyNote": gettext!(
            "On export: <b>{}</b> — {}. <a href=\"prefs\">{}</a>",
            policy_name(policy),
            policy_hint(policy),
            gettext("Preferences")
        ),
        "prefs": {
            "policy": Policy::ALL.iter().position(|&p| p == policy).unwrap_or(1),
            "suffix": app.prefs.suffix,
            "author": defaults.creator,
            "copyright": defaults.copyright,
            "email": defaults.email,
            "website": defaults.website,
            "background": app.prefs.background,
        },
    })
}

fn film_name(f: Film) -> String {
    match f {
        Film::Fine => gettext("Fine colour film, ISO 100"),
        Film::Standard => gettext("Colour film, ISO 400"),
        Film::Fast => gettext("Fast colour film, ISO 800"),
        Film::Pushed => gettext("Pushed colour film, ISO 3200"),
        Film::Tabular => gettext("Fine black & white, ISO 100"),
        Film::Classic => gettext("Classic black & white, ISO 400"),
        Film::MediumFormat => gettext("Medium format"),
        Film::Super16 => gettext("Super 16 cinema"),
    }
}

/// What an AI mask finds.
fn concept_name(c: Concept) -> String {
    match c {
        Concept::Sky => gettext("Sky"),
        Concept::Subject => gettext("Subject"),
        Concept::Background => gettext("Background"),
        Concept::People => gettext("People"),
        Concept::Face => gettext("Faces"),
        Concept::Skin => gettext("Skin"),
        Concept::Hair => gettext("Hair"),
        Concept::Eyes => gettext("Eyes"),
        Concept::Lips => gettext("Lips"),
        Concept::Clothes => gettext("Clothes"),
        Concept::Vegetation => gettext("Vegetation"),
        Concept::Water => gettext("Water"),
        Concept::Buildings => gettext("Buildings"),
        Concept::Mountains => gettext("Mountains"),
        Concept::Ground => gettext("Ground"),
        Concept::Animals => gettext("Animals"),
        Concept::Vehicles => gettext("Vehicles"),
        Concept::Snow => gettext("Snow"),
    }
}

fn concept_names(all: &[Concept]) -> String {
    all.iter().map(|c| concept_name(*c)).collect::<Vec<_>>().join(", ")
}

/// What the AI masks are up to, if it needs saying.
fn ai_text(s: &AiMasks) -> Option<String> {
    Some(match s {
        AiMasks::Missing(m) => {
            let (licence, at) = m.licence();
            gettext!(
                "This mask needs the {} network: {} MB to download once, free under the <a href=\"{}\">{}</a>. Photos never leave this device.",
                m.name(),
                m.megabytes(),
                at,
                licence
            )
        }
        AiMasks::Downloading(m, _) => gettext!("Downloading {}…", m.name()),
        AiMasks::Looking(c) => gettext!("Looking for: {}…", concept_names(c)),
        AiMasks::NotFound(c) => gettext!("Not found in this photo: {}", concept_names(c)),
        AiMasks::Failed(e) => gettext!("AI masks unavailable: {}", e),
        AiMasks::Ready => return None,
    })
}

/// What the deblurring is up to, if it needs saying.
fn deblur_text(s: &Deblur) -> Option<String> {
    Some(match s {
        Deblur::Missing(m, why) if why.is_empty() => {
            let (licence, at) = m.licence();
            gettext!(
                "Deblurring needs the {} network: {} MB to download once, free under the <a href=\"{}\">{}</a>. Photos never leave this device.",
                m.name(),
                m.megabytes(),
                at,
                licence
            )
        }
        Deblur::Missing(m, why) => gettext!("{} could not be downloaded: {}", m.name(), why),
        Deblur::Downloading(m, _) => gettext!("Downloading {}…", m.name()),
        Deblur::Running(_) => gettext("Deblurring… You can go on editing."),
        Deblur::Failed(e) => gettext!("Deblurring unavailable: {}", e),
        Deblur::Idle | Deblur::Ready => return None,
    })
}

fn kind_name(k: Kind) -> String {
    match k {
        Kind::Linear => gettext("Linear"),
        Kind::Radial => gettext("Radial"),
        Kind::Brush => gettext("Brush"),
        Kind::Luminance => gettext("Tones"),
        Kind::Color => gettext("Colour"),
        Kind::Ai(c) => concept_name(c),
    }
}

fn kind_tip(k: Kind) -> String {
    match k {
        Kind::Linear => gettext("Linear gradient: drag on the photo from where it acts to where it fades out"),
        Kind::Radial => gettext("Radial gradient: drag on the photo from the centre out"),
        Kind::Brush => gettext("Brush: paint where the mask acts"),
        Kind::Luminance => gettext("Tones: acts on the shadows, midtones or highlights"),
        Kind::Color => gettext("Colour: click a colour on the photo to act on it"),
        Kind::Ai(c) => gettext!("{}: found in the photo by AI", concept_name(c)),
    }
}

fn mode_name(m: Mode) -> String {
    match m {
        Mode::Add => gettext("Add"),
        Mode::Subtract => gettext("Subtract"),
        Mode::Intersect => gettext("Intersect"),
    }
}

fn kind(k: Kind) -> Value {
    json!({ "key": k, "name": kind_name(k), "tip": kind_tip(k), "icon": k.icon(), "ai": k.is_ai() })
}

/// What the AI masks are up to, with the download's progress, or whether there is one to start.
fn ai(app: &App) -> Option<Value> {
    let s = app.ai_masks.as_ref()?;
    let fraction = if let AiMasks::Downloading(_, f) = s { Some(*f) } else { None };
    if fraction.is_none() && concepts(&app.grade.masks, false).is_empty() {
        return None;
    }
    let mut status = status(ai_text(s)?, fraction, matches!(s, AiMasks::Missing(_)), fraction.is_some());
    status["busy"] = matches!(s, AiMasks::Looking(_)).into();
    Some(status)
}

/// The same of the deblurring.
fn deblur(app: &App) -> Option<Value> {
    let s = &app.deblur;
    let fraction = if let Deblur::Downloading(_, f) | Deblur::Running(f) = s { Some(*f) } else { None };
    Some(status(deblur_text(s)?, fraction, matches!(s, Deblur::Missing(..)), matches!(s, Deblur::Downloading(..))))
}

/// What AiStatus.qml shows.
fn status(text: String, fraction: Option<f32>, missing: bool, downloading: bool) -> Value {
    json!({ "text": text, "fraction": fraction, "missing": missing, "downloading": downloading })
}

/// The Masks tab, and its handles on the canvas in device pixels.
fn masks(app: &App) -> Value {
    let (e, list) = (&app.editor, &app.grade.masks);
    let name = |i: usize, f: &Mask| match f.name.as_str() {
        "" => format!("{} {}", kind_name(f.parts[0].shape.kind()), i + 1),
        n => n.to_owned(),
    };
    let selected = e.mask.and_then(|i| list.get(i));
    let painting = e.painting(list);
    let part = e.current(list);
    let field = |f| part.filter(|_| f != PartField::Opacity || selected.is_some_and(|s| s.parts.len() > 1))?.field(f);
    let canvas = app.mask_view().map(|v| {
        let idle = e.armed.is_none() && !painting;
        let shape = part.filter(|_| idle).map(|p| &p.shape);
        let lines = shape.map(|s| s.outline()).unwrap_or_default().into_iter().map(|(line, dashed)| {
            json!({ "dashed": dashed, "points": line.into_iter().map(|p| v.canvas(p)).collect::<Vec<_>>() })
        });
        let grips = shape
            .map(|s| s.grips())
            .unwrap_or_default()
            .into_iter()
            .map(|(g, p)| json!({ "at": v.canvas(p), "move": g == Grip::Move }));
        let pins = list
            .iter()
            .enumerate()
            .filter(|(i, _)| idle && Some(*i) != e.mask)
            .filter_map(|(_, f)| Some(json!({ "at": v.canvas(f.anchor()?), "on": f.on })));
        json!({
            "lines": lines.collect::<Vec<_>>(),
            "grips": grips.collect::<Vec<_>>(),
            "pins": pins.collect::<Vec<_>>(),
            "brush": painting.then(|| e.brush.radius * v.unit()),
        })
    });
    json!({
        "list": list.iter().enumerate().map(|(i, f)| {
            let kind = f.parts[0].shape.kind();
            json!({ "name": name(i, f), "icon": kind.icon(), "ai": kind.is_ai(), "on": f.on })
        }).collect::<Vec<_>>(),
        "selected": e.mask,
        "name": e.mask.and_then(|i| Some(name(i, list.get(i)?))),
        "amount": selected.map(|f| f.amount),
        "detail": selected.map(|f| f.detail),
        "parts": selected.map(|f| f.parts.iter().map(|p| json!({
            "name": kind_name(p.shape.kind()),
            "icon": p.shape.kind().icon(),
            "ai": p.shape.kind().is_ai(),
            "modeName": mode_name(p.mode),
            "modeIcon": p.mode.icon(),
            "modeNext": p.mode.next(),
            "invert": p.invert,
        })).collect::<Vec<_>>()).unwrap_or_default(),
        "part": e.part,
        "kind": part.map(|p| p.shape.kind()),
        "low": field(PartField::Low),
        "high": field(PartField::High),
        "grow": field(PartField::Grow),
        "soft": field(PartField::Soft),
        "range": field(PartField::Range),
        "feather": field(PartField::Feather),
        "opacity": field(PartField::Opacity),
        "armed": e.armed.map(|a| a.0),
        "armedNew": e.armed.is_some_and(|a| a.1 == Target::New),
        "armedPick": e.armed.is_some_and(|a| a.1 == Target::Replace),
        "show": e.show,
        "tint": e.tint,
        "painting": painting,
        "brush": { "size": e.brush.size(), "feather": e.brush.feather, "flow": e.brush.flow, "erase": e.brush.erase, "follow": e.brush.follow, "edges": e.brush.edges },
        "grain": selected.map(|f| f.adjust.grain),
        "canvas": canvas,
        "ai": ai(app),
        "aiReady": matches!(app.ai_masks, Some(AiMasks::Ready)) && !concepts(&app.grade.masks, false).is_empty(),
        "cursor": app.mask_cursor,
    })
}

fn layers(list: &[LabLayer]) -> Value {
    Value::Array(
        list.iter()
            .map(|l| {
                let (kind, badge, title, to) = match &l.kind {
                    LabKind::Lut(lut) => ("lut", lut.format.badge(), lut.title.clone(), l.input),
                    LabKind::Grade => ("grade", "GRADE", gettext("Current grade"), l.input),
                    LabKind::Convert(p) => ("convert", "CONV", gettext("Conversion"), *p),
                };
                json!({
                    "kind": kind,
                    "badge": badge,
                    "title": title,
                    "intensity": (l.intensity * 100.0).round(),
                    "inputIndex": Profile::ALL.iter().position(|&q| q == to).unwrap_or(0),
                    "on": l.on,
                })
            })
            .collect(),
    )
}

/// Plain-words description of what the exported LUT does.
fn summary(layers: &[LabLayer], blend: Blend, input: Profile) -> String {
    if layers.is_empty() {
        return String::new();
    }
    let name = |l: &LabLayer| match &l.kind {
        LabKind::Lut(lut) => format!("«{}» ({:.0}%)", lut.title, l.intensity * 100.0),
        LabKind::Grade => format!("{} ({:.0}%)", gettext("current grade"), l.intensity * 100.0),
        LabKind::Convert(p) => gettext!("conversion to {}", p.name()),
    };
    let mut steps = vec![gettext!("Input: {}", input.name())];
    let mut at = input;
    match blend {
        Blend::Chain => {
            for l in layers.iter().filter(|l| l.on) {
                if let LabKind::Lut(_) = l.kind
                    && l.input != at
                {
                    steps.push(gettext!("converted to {}", l.input.name()));
                }
                steps.push(name(l));
                at = match l.kind {
                    LabKind::Convert(p) => p,
                    _ => Profile::Standard,
                };
            }
        }
        Blend::Mix => {
            let looks: Vec<String> =
                layers.iter().filter(|l| l.on && !matches!(l.kind, LabKind::Convert(_))).map(name).collect();
            steps.push(gettext!("mix of {}", looks.join(" + ")));
            at = Profile::Standard;
            for l in layers.iter().filter(|l| l.on) {
                if let LabKind::Convert(p) = l.kind {
                    steps.push(name(l));
                    at = p;
                }
            }
        }
    }
    let out = if at.is_log() { at.name().to_string() } else { "Rec.709".into() };
    steps.push(gettext!("Output: {}", out));
    steps.join("  →  ")
}

fn chain_hint() -> String {
    gettext("Chain: layers apply one after another; intensity fades each step.")
}

fn mix_hint() -> String {
    gettext(
        "Mix: every LUT gets the same input; outputs are averaged in OKLab weighted by intensity \
         (below 100% the rest is the neutral image). Conversions apply to the result.",
    )
}

fn mono_filters() -> Vec<Value> {
    let names =
        [gettext("No filter"), gettext("Yellow"), gettext("Orange"), gettext("Red"), gettext("Green"), gettext("Blue")];
    let filters = names.into_iter().zip(rawvibes_core::grade::MONO_FILTERS);
    filters.map(|(name, (swatch, weights))| json!({ "name": name, "swatch": swatch, "weights": weights })).collect()
}

fn band_names() -> [String; 8] {
    [
        gettext("Reds"),
        gettext("Oranges"),
        gettext("Yellows"),
        gettext("Greens"),
        gettext("Teals"),
        gettext("Blues"),
        gettext("Purples"),
        gettext("Magentas"),
    ]
}

/// Swatches and slider tracks in OKLCh from the shader's own band hues: each track shows what moving it does.
fn band_colours() -> Value {
    Value::Array(
        BAND_HUES
            .iter()
            .map(|&h| {
                let hue: Vec<String> =
                    [-1.0, -0.5, 0.0, 0.5, 1.0].iter().map(|t| hex(0.72, 0.13, h + t * BAND_HUE_RANGE)).collect();
                json!({
                    "swatch": hex(0.68, 0.15, h),
                    "hue": hue,
                    "sat": [hex(0.72, 0.0, h), hex(0.72, 0.2, h)],
                    "lum": [hex(0.38, 0.1, h), hex(0.92, 0.1, h)],
                })
            })
            .collect(),
    )
}

/// An OKLCh colour as `#rrggbb`, clipped to sRGB.
fn hex(l: f32, c: f32, h: f32) -> String {
    let [r, g, b] = oklch_to_srgb(l, c, h).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The hue curves' x axis: 72 steps around the OKLCh hue circle, as the shader sees it.
fn hue_strip() -> Vec<String> {
    (0..72)
        .map(|i| {
            let t = (i as f32 + 0.5) / 72.0;
            hex(0.72, 0.13, t * std::f32::consts::TAU)
        })
        .collect()
}

fn wb_presets() -> Vec<String> {
    std::iter::once(gettext("As shot"))
        // Same order as WB_PRESETS (literal calls, so xgettext finds them).
        .chain([
            gettext("Daylight"),
            gettext("Cloudy"),
            gettext("Shade"),
            gettext("Tungsten"),
            gettext("Fluorescent"),
            gettext("Flash"),
        ])
        .take(WB_PRESETS.len() + 1)
        .chain(std::iter::once(gettext("Custom")))
        .collect()
}

/// As the filmstrip marks a photo (`qt/qml/Theme.qml` `labels`); None has none.
fn label_colour(l: Label) -> Option<&'static str> {
    match l {
        Label::None => None,
        Label::Red => Some("#e5534b"),
        Label::Yellow => Some("#e0c040"),
        Label::Green => Some("#57c46a"),
        Label::Blue => Some("#5b8def"),
        Label::Purple => Some("#b06ce0"),
    }
}

fn label_name(l: Label) -> String {
    match l {
        Label::None => gettext("No label"),
        Label::Red => gettext("Red"),
        Label::Yellow => gettext("Yellow"),
        Label::Green => gettext("Green"),
        Label::Blue => gettext("Blue"),
        Label::Purple => gettext("Purple"),
    }
}

/// The filmstrip filter's rows: all, at least n stars, then each colour label.
fn roll_filters() -> Vec<String> {
    let mut rows = vec![gettext("All photos")];
    rows.extend((1..=5).map(|n| if n == 5 { "★".repeat(5) } else { format!("{} +", "★".repeat(n)) }));
    rows.extend(Label::ALL.iter().skip(1).map(|&l| label_name(l)));
    rows
}

fn lens_label(status: &LensStatus) -> String {
    match status {
        LensStatus::Auto(name) => gettext!("{} · automatic", name),
        LensStatus::Chosen(name) => gettext!("{} · chosen", name),
        LensStatus::NeedsFocal(name) => gettext!("{}: type in the focal length", name),
        LensStatus::NotFound => gettext("None found"),
        LensStatus::Off => gettext("No profile"),
        LensStatus::NoDatabase => gettext("No lens database: install lensfun"),
    }
}

fn format_label(f: PhotoFormat) -> String {
    match f {
        PhotoFormat::Jpeg => gettext("JPEG · 8-bit, for sharing"),
        PhotoFormat::UltraHdr => gettext("JPEG HDR · gain map, brighter highlights on HDR screens"),
        PhotoFormat::JxlHdr => gettext("JPEG XL HDR · Rec.2100 PQ, small files"),
        PhotoFormat::AvifHdr => gettext("AVIF HDR · Rec.2100 PQ, for the web"),
        PhotoFormat::PngHdr => gettext("PNG HDR · 16-bit Rec.2100 PQ, lossless"),
        PhotoFormat::Png16 => gettext("PNG · 16-bit, lossless"),
        PhotoFormat::Tiff16 => gettext("TIFF · 16-bit, for print and editing"),
    }
}

fn policy_name(p: Policy) -> String {
    match p {
        Policy::All => gettext("All"),
        Policy::Essential => gettext("Essential"),
        Policy::Copyright => gettext("Copyright only"),
        Policy::None => gettext("None"),
    }
}

fn policy_hint(p: Policy) -> String {
    match p {
        Policy::All => gettext("Everything the camera recorded, location and serial numbers included"),
        Policy::Essential => gettext("Camera, exposure, date, rights and description; no location, no serial numbers"),
        Policy::Copyright => gettext("Only the creator, copyright and contact"),
        Policy::None => gettext("No metadata at all"),
    }
}

fn profile_hint(p: Profile) -> String {
    if p.is_log() {
        gettext!(
            "The photo's signal: RAWs are developed into {}, a JPEG or TIFF must already be in it. The exported LUT goes from this log to Rec.709.",
            p.name()
        )
    } else {
        gettext(
            "The photo's signal and the exported LUT's input. Standard: a normal picture (Rec.709), like a camera's standard picture profile.",
        )
    }
}

/// Under the photo: camera · lens · focal length.
fn photo_info(m: Option<&RawMetadata>) -> String {
    let Some(m) = m else { return String::new() };
    let focal = m.exif.focal_length.filter(|r| r.d != 0).map(|r| format!("{} mm", r.as_f32().round()));
    [Some(meta::camera_name(m)), meta::lens_name(m), focal]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn meta_view(m: &Meta, defaults: &Meta) -> Value {
    json!({
        "title": m.title,
        "caption": m.caption,
        "keywords": m.keywords,
        "creator": m.creator,
        "copyright": m.copyright,
        "city": m.city,
        "country": m.country,
        "creatorDefault": defaults.creator,
        "copyrightDefault": defaults.copyright,
    })
}

/// The camera's facts of the open photo: headline, exposure, focal length, date, location; dashes when none.
fn camera_card(src: Option<&RawMetadata>) -> Value {
    let location = src.map(|s| {
        if s.exif.gps.as_ref().is_some_and(|g| g.gps_latitude.is_some()) {
            gettext("Recorded")
        } else {
            gettext("None")
        }
    });
    let s = src.map(meta::Shot::of).unwrap_or_default();
    let all = [s.gear, s.exposure, s.focal, s.taken, location.unwrap_or_default()];
    json!(all.map(|v| if v.is_empty() { "—".into() } else { v }))
}
