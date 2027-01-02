//! The editor's flows, ported from the GTK UI's `App` methods: what the widgets showed is now state.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use rawvibes_core::crop::{self, Crop, Ratio};
use rawvibes_core::develop::{Camera, Detail, Develop, WB_PRESETS};
use rawvibes_core::export::PhotoFormat;
use rawvibes_core::gpu::{Done, Job, PhotoExport, ThumbBase};
use rawvibes_core::grade::Grade;
use rawvibes_core::lab::{Blend, Layer, Source, Stack};
use rawvibes_core::lens;
use rawvibes_core::lut::{self, Lut3d, LutEntry, MAX_LIBRARY};
use rawvibes_core::matching::{self, Match};
use rawvibes_core::meta::{self, RawMetadata};
use rawvibes_core::photo::{Decoded, PREVIEW_MAX, Photo, is_photo, is_raw};
use rawvibes_core::preset::{self, Preset};
use rawvibes_core::profiles::Profile;
use rawvibes_core::raw::read_raw;
use rawvibes_core::scopes::{HIST_H, HIST_W, Scopes, VEC_SIZE};
use rawvibes_core::sidecar::{Label, LookRef, Off, Sidecar, missing_looks, with_missing};
use rawvibes_core::view::{Region, Zoom};

use super::*;

impl App {
    pub fn split_value(&self) -> f32 {
        if self.compare { self.split } else { 0.0 }
    }

    fn active_source(&self) -> Option<&(Arc<Photo>, Profile)> {
        if self.show_chart { self.chart.as_ref() } else { self.photo.as_ref() }
    }

    pub fn has_source(&self) -> bool {
        self.active_source().is_some()
    }

    /// Profile of the pixels currently shown (photo or chart).
    pub fn source_profile(&self) -> Profile {
        self.active_source().map_or(Profile::Standard, |s| s.1)
    }

    /// Sends the active source (photo or test chart) to the GPU and redraws.
    pub(super) fn show_source(&mut self) {
        let Some((img, profile)) = self.active_source().cloned() else {
            self.ui.canvas = "empty";
            return;
        };
        // The shader decodes the profile the pixels were actually encoded in.
        self.grade.params.set_input(profile);
        if self.view_zoom().is_some() {
            self.request_view();
        } else {
            self.send(Job::SetPhoto(img));
            self.sent = None;
        }
        self.ui.canvas = "image";
        self.gallery_stale = true;
        self.refresh();
    }

    /// The grade as previewed and exported: switched-off sections are neutral.
    pub fn graded(&self) -> Grade {
        let mut g = self.grade.clone();
        bypass_off(&mut g, &self.off);
        g
    }

    pub(super) fn render(&mut self) {
        let grade = self.canvas_grade(false);
        let req = Some((grade, self.split_value()));
        if self.has_source() && (self.show_chart || !self.opening) && self.sent != req {
            self.sent = req;
            let (grade, split) = self.sent.clone().expect("set above");
            self.send(Job::Render(grade, split));
            // Zoomed, the whole photo under the view follows the edit once it rests.
            if self.view_zoom().is_some() {
                self.timers.debounce(DEVELOP_SETTLE, Msg::BaseWanted);
            }
        }
        if self.camera().is_some() && self.mask_details() != self.details_sent {
            self.develop_changed();
        }
        self.render_roll();
        self.schedule_save();
    }

    /// Whether the photo is in black & white now: the tools that only change colour do nothing.
    pub fn grey(&self) -> bool {
        self.grade.params.mixer_mono > 0.5 && !self.off.contains(&Off::Grade(Stage::Mixer))
    }

    /// Whether the channel mixer shown acts: the photo's not in black & white, a mask's whenever the photo is in colour
    /// (black & white may be switched off by its eye).
    pub fn mixer_works(&self) -> bool {
        if self.in_masks() { !self.grey() } else { self.grade.params.mixer_mono <= 0.5 }
    }

    /// Whether the photo shows the skin found: not while grey, when its switch is out of reach.
    pub fn skin_shown(&self) -> bool {
        self.ui.skin_show && !self.grey()
    }

    /// The grade the canvas shows, its vignette placed for the zoomed view (or, `whole`, the whole photo).
    pub(super) fn canvas_grade(&self, whole: bool) -> Grade {
        let mut grade = self.graded();
        grade.params.overlay = if self.skin_shown() { 2 } else { self.overlay as u32 };
        if self.show_chart {
            grade.masks.clear(); // they are the photo's
        } else if self.in_masks() {
            self.editor.show_mask(&mut grade.params);
        }
        // No HDR rendition for an SDR surface: it would be read back only to be dropped.
        if self.hdr_preview && crate::hdr::surface() {
            grade.params.hdr_stops = self.headroom;
        }
        // Where the shown image sits in the crop, for the creative vignette.
        if let (Some(shown), Some(crop), Some(size)) = (self.shown_region(), self.crop_region(), self.size()) {
            let visible = self.view_zoom().filter(|_| !whole).and(self.view_region).unwrap_or(shown);
            grade.params.frame(&visible, &crop, size);
        }
        grade
    }

    /// The open photo's edits, as its sidecar holds them.
    pub(super) fn sidecar_state(&self) -> Sidecar {
        let looks = self
            .looks
            .iter()
            .filter_map(|l| {
                let path = l.path.clone()?;
                Some(LookRef { path, intensity: l.intensity, input: l.input, on: l.on })
            })
            .collect();
        let looks = with_missing(looks, &self.missing_looks);
        let (mut grade, look_blend) = (self.grade.clone(), self.look_blend);
        // The input decoding belongs to the photo, not its edits (`apply_grade` keeps it).
        let neutral = Grade::default().params;
        (grade.params.input, grade.params.gamut) = (neutral.input, neutral.gamut);
        // The lens profile is the photo's, found again on load: not an edit, nor saved.
        let develop = Develop { detail: Detail { lens: None, ..self.develop.detail }, ..self.develop };
        Sidecar {
            develop,
            grade,
            crop: self.crop,
            ratio: self.ratio,
            looks,
            look_blend,
            rating: self.rating,
            label: self.label,
            profile: Some(self.profile),
            off: self.off.clone(),
            meta: self.meta.clone(),
            lens_profile: self.lens_profile.clone(),
        }
    }

    /// Adds the open photo's edits to its undo history when they changed since the step shown.
    /// Stars, labels and metadata are not edits: they never make a step.
    pub(super) fn record_edits(&mut self) {
        if self.path.is_none() || self.saved.is_none() || self.looks_loading {
            return;
        }
        let now = self.sidecar_state();
        let same =
            |s: &Sidecar| Sidecar { rating: now.rating, label: now.label, meta: now.meta.clone(), ..s.clone() } == now;
        if self.history.get(self.undo_at).is_some_and(|(s, _)| same(s)) {
            return;
        }
        self.history.truncate(self.undo_at + 1);
        self.history.push((now, self.looks.clone()));
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
        self.undo_at = self.history.len() - 1;
    }

    pub(super) fn reset_history(&mut self) {
        (self.history, self.undo_at) = (Vec::new(), 0);
        self.record_edits();
    }

    pub fn can_undo(&self) -> bool {
        self.undo_at > 0
    }

    pub fn can_redo(&self) -> bool {
        self.undo_at + 1 < self.history.len()
    }

    /// Shows undo step `back` (true) or forward, keeping the photo's stars, label and metadata.
    pub(super) fn step_history(&mut self, back: bool) {
        self.record_edits(); // an edit made under a second ago is a step too
        let to = if back { self.undo_at.checked_sub(1) } else { Some(self.undo_at + 1) };
        let Some((i, edits)) = to.and_then(|i| Some((i, self.history.get(i)?.clone()))) else { return };
        self.undo_at = i;
        self.restore_edits(edits);
    }

    /// Puts `edits` on the open photo: develop, grade, crop and looks.
    pub(super) fn restore_edits(&mut self, (mut sc, looks): Edits) {
        // As applied: a section switched on or off develops too.
        let develop = self.applied_develop();
        // Stars, label and metadata are not edits: undo, paste and undoing a reset leave them.
        (sc.rating, sc.label, sc.meta) = (self.rating, self.label, self.meta.clone());
        let refs = std::mem::take(&mut sc.looks);
        self.restore_sidecar(sc);
        self.replace_looks(looks, &refs);
        if self.applied_develop() != develop {
            self.develop_changed();
        }
        self.crop_changed();
    }

    /// The open photo's stars and label onto its filmstrip card.
    pub(super) fn show_marks(&mut self) {
        let (rating, label) = (self.rating, self.label);
        // By path: while another photo loads, `active` already points at it.
        if let Some(it) = self.roll.iter_mut().find(|it| Some(&it.path) == self.path.as_ref()) {
            (it.rating, it.label) = (rating, label);
        }
    }

    /// The filmstrip filter shows a photo with these marks.
    pub fn shows(&self, rating: u8, label: Label) -> bool {
        shown(self.ui.roll_filter, rating, label)
    }

    /// Pastes the copied edits onto the open photo.
    pub(super) fn paste_edits(&mut self) {
        let Some((sc, looks)) = self.clipboard.clone().filter(|_| self.path.is_some()) else { return };
        self.record_edits();
        let sc = pasted(&sc, &self.sidecar_state());
        self.restore_edits((sc, looks));
        self.toast(&gettext("Edits pasted: Ctrl+Z undoes it"));
    }

    /// Pastes the copied edits onto every photo the filmstrip shows but the open one,
    /// straight into their sidecars. Returns how many took them, and the failures.
    pub(super) fn paste_all(&mut self, (edits, looks): &Edits) -> (usize, Vec<String>) {
        let (mut n, mut failed) = (0, Vec::new());
        let filter = self.ui.roll_filter;
        for it in &mut self.roll {
            // By path: while another photo loads, `active` already points at it.
            if Some(&it.path) == self.path.as_ref() || !shown(filter, it.rating, it.label) {
                continue;
            }
            let r = Sidecar::load(&it.path).and_then(|sc| {
                let sc = pasted(edits, &sc.unwrap_or_default());
                sc.save(&it.path).map(|_| sc)
            });
            match r {
                Ok(sc) => {
                    (it.grade, it.looks) = (card_grade(&sc), looks.clone());
                    n += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", file_label(&it.path))),
            }
        }
        (n, failed)
    }

    pub(super) fn batch_stop(&mut self) {
        self.batch_end(&gettext("Export stopped"));
    }

    /// Ends the batch with `toast`, and reopens the photo open before it.
    fn batch_end(&mut self, toast: &str) {
        let Some(b) = self.batch.take() else { return };
        self.ui.export.busy = false;
        self.toast(toast);
        if let Some(i) = b.back.and_then(|p| self.roll.iter().position(|it| it.path == p))
            && Some(i) != self.active
        {
            self.load_active(i);
        }
    }

    /// Exports the next photo of the batch, or ends it.
    pub(super) fn batch_next(&mut self) {
        if self.batch.as_ref().is_some_and(|b| b.stop) {
            return self.batch_stop();
        }
        let Some(b) = self.batch.as_mut() else { return };
        let Some(path) = b.left.pop() else {
            let done = b.total - b.failed.len();
            // iPadOS: the folder's path is the system's, long and never shown in the Files app.
            let dir = if cfg!(target_os = "ios") { file_label(&b.dir) } else { b.dir.display().to_string() };
            let written = (done > 0).then(|| b.dir.clone());
            let toast = if b.failed.is_empty() {
                gettext!("{} photos exported to {}", done, dir)
            } else {
                gettext!("{} photos exported, {} failed: {}", done, b.failed.len(), b.failed.join("; "))
            };
            self.batch_end(&toast);
            self.written = written;
            self.ui.export.open = false;
            return;
        };
        let i = b.total - b.left.len();
        self.ui.export.step = gettext!("Photo {} of {}", i, b.total);
        b.waiting = Some(path.clone());
        match self.roll.iter().position(|it| it.path == path) {
            Some(i) if Some(i) != self.active || self.decoded.is_none() => self.load_active(i),
            Some(_) => self.batch_ready(),
            None => {
                if let Some(b) = self.batch.as_mut() {
                    b.failed.push(gettext!("{}: no longer in the filmstrip", file_label(&path)));
                }
                self.batch_next();
            }
        }
    }

    /// Exports the batch's photo once it is open, its looks loaded.
    pub(super) fn batch_ready(&mut self) {
        let Some(b) = self.batch.as_mut() else { return };
        if b.waiting.is_none()
            || b.waiting != self.path
            || self.looks_loading
            || self.camera_pending
            || self.decoded.is_none()
        {
            return;
        }
        let path = b.waiting.take().expect("checked above");
        let ext = self.ui.export.format.unwrap_or(PhotoFormat::Jpeg).ext();
        let stem = stem_label(&path).unwrap_or_default();
        // Never over an existing file: a RAW+JPEG pair, or a photo of the strip itself.
        let out = free_path(&b.dir, &stem, ext, &export_suffix());
        if !self.export_to(out) {
            if let Some(b) = self.batch.as_mut() {
                b.failed.push(gettext!("{}: cannot export", file_label(&path)));
            }
            self.batch_next();
        }
    }

    /// The open RAW's lens profile from the database: the one picked, or the one its EXIF names.
    pub(super) fn find_lens(&self) -> LensView {
        let src = self.camera_meta();
        let exif = src.map(|m| &m.exif);
        let value = |r: Option<meta::Rational>| r.filter(|r| r.d != 0).map_or(0.0, |r| r.as_f32());
        let (exif_focal, aperture) = (value(exif.and_then(|e| e.focal_length)), value(exif.and_then(|e| e.fnumber)));
        let distance = value(exif.and_then(|e| e.subject_distance));
        let mut view = LensView {
            profile: None,
            lens: None,
            status: LensStatus::NoDatabase,
            focal: exif_focal,
            aperture,
            asked: false,
        };
        let Some(db) = self.lens_db.as_deref() else { return view };
        let camera = src.and_then(|m| db.find_camera(&m.make, &m.model));
        let (lens, chosen) = match &self.lens_profile {
            Some(c) if c.model.is_empty() => return LensView { status: LensStatus::Off, ..view },
            Some(c) => {
                let pick = |typed: f32, exif: f32| if typed > 0.0 { typed } else { exif };
                (view.focal, view.aperture) = (pick(c.focal, exif_focal), pick(c.aperture, aperture));
                (db.lens(&c.maker, &c.model), true)
            }
            None => (db.find_lens(camera, "", &src.and_then(meta::lens_name).unwrap_or_default()), false),
        };
        let Some(found) = lens else { return LensView { status: LensStatus::NotFound, asked: chosen, ..view } };
        let name = found.model.clone();
        view.lens = Some((found.maker.clone(), name.clone()));
        match lens::calib_at(found, view.focal, view.aperture, distance) {
            Some(c) => LensView {
                profile: Some(lens::Profile::new(found, c, camera.map(|c| c.crop))),
                status: if chosen { LensStatus::Chosen(name) } else { LensStatus::Auto(name) },
                // A manual lens records no focal length: its row stays open to change it.
                asked: chosen || exif_focal <= 0.0,
                ..view
            },
            None => LensView { status: LensStatus::NeedsFocal(name), asked: true, ..view },
        }
    }

    /// Puts the open RAW's lens profile into the development and the Lens section;
    /// re-develops when it changed and `redevelop` says so.
    pub(super) fn update_lens(&mut self, redevelop: bool) {
        let LensView { profile, status, focal, aperture, asked, .. } = self.find_lens();
        let changed = self.develop.detail.lens != profile;
        self.develop.detail.lens = profile;
        (self.ui.lens_status, self.ui.lens_focal, self.ui.lens_aperture, self.ui.lens_asked) =
            (Some(status), focal, aperture, asked);
        if changed && redevelop && self.camera().is_some() {
            self.develop_changed();
        }
    }

    pub fn has_lens_profile(&self) -> bool {
        self.develop.detail.lens.is_some()
    }

    /// What the open photo's camera recorded; never another photo's, whose load is still on its way.
    pub fn camera_meta(&self) -> Option<&RawMetadata> {
        self.source_meta.as_ref().filter(|(p, _)| Some(p) == self.path.as_ref()).map(|(_, m)| &**m)
    }

    /// The metadata an export of `crop` embeds: the photo's, with the author defaults, as Preferences allow.
    fn export_tags(&self, crop: &Region) -> meta::Tags {
        let src = self.camera_meta();
        let m = meta::with_defaults(&self.meta, &self.prefs.author, src.and_then(meta::capture_year));
        meta::tags(src, &m, self.prefs.policy, Decoded::fit_size(crop, u32::MAX))
    }

    /// Starts exporting the open photo to `path`; false if there is none.
    pub(super) fn export_to(&mut self, path: PathBuf) -> bool {
        let (Some(decoded), Some(crop)) = (self.decoded.clone(), self.crop_region()) else { return false };
        let cancel = Arc::new(AtomicBool::new(false));
        self.exporting = Some(cancel.clone());
        if self.batch.is_none() {
            (self.ui.export.busy, self.ui.export.progress) = (true, 0.0);
        }
        let format = self.ui.export.format.unwrap_or(PhotoFormat::Jpeg);
        let (quality, headroom) = (self.ui.export.quality, self.headroom);
        let mut grade = self.graded();
        // In a batch the photo was not shown yet: the grade still decodes the profile of the one before.
        grade.params.set_input(self.profile);
        if format.hdr() {
            grade.params.hdr_stops = headroom;
        }
        // Remembered as used, not per spin tick.
        let _ = settings::set_value(settings::EXPORT_FORMAT, format.tag());
        let _ = settings::set_value(settings::JPEG_QUALITY, &quality.to_string());
        let tags = self.export_tags(&crop);
        if matches!(format, PhotoFormat::Jpeg | PhotoFormat::UltraHdr)
            && tags.xmp.as_deref().is_some_and(|x| !export::xmp_fits_jpeg(x))
        {
            self.toast(&gettext("Title, keywords and rights are too long for a JPEG: exported without them"));
        }
        let job = Job::ExportPhoto(Box::new(PhotoExport {
            decoded,
            source: self.path.clone().unwrap_or_default(),
            crop,
            develop: self.applied_develop(),
            profile: self.profile,
            grade,
            look: self.look_stack(self.look_layers()),
            format,
            quality,
            path,
            cancel,
            tags,
        }));
        self.send(job);
        true
    }

    /// The dialog's button: choose the file, or stop the running export.
    pub(super) fn export_go(&mut self) {
        if let Some(b) = self.batch.as_mut() {
            b.stop = true;
        }
        if let Some(cancel) = &self.exporting {
            return cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if self.batch.is_some() {
            return self.batch_stop();
        }
        if self.ui.export.all {
            let folder = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
            let options = serde_json::json!({ "title": gettext("Export Photos To"), "folder": folder });
            return self.ask("folder", options, |a| a.path().map(Msg::BatchTo));
        }
        let Some(path) = self.path.clone() else { return };
        let format = self.ui.export.format.unwrap_or(PhotoFormat::Jpeg);
        let stem = stem_label(&path).unwrap_or_default();
        let photo = self.path.clone();
        self.ask(
            "save",
            serde_json::json!({
                "title": gettext("Export Photo"),
                // Never the original's own name: a JPEG source sits in the same folder.
                "name": edit_name(&stem, format.ext(), &export_suffix()),
                "filters": [format!("{} (*.{})", format.ext().to_uppercase(), format.ext())],
                "folder": path.parent(),
            }),
            move |a| Some(Msg::IfStillOpen(photo, Box::new(Msg::ExportPhotoTo(a.path()?)))),
        );
    }

    /// Replaces the look stack, `refs` in its sidecar: those `looks` lacks stay there. A sidecar load still in flight
    /// becomes stale. Returns the stack it replaced.
    pub(super) fn replace_looks(&mut self, looks: Vec<LabLayer>, refs: &[LookRef]) -> Vec<LabLayer> {
        self.looks_gen += 1;
        self.looks_loading = false;
        self.missing_looks = missing_looks(refs, looks.iter().filter_map(|l| l.path.as_deref()));
        let old = std::mem::replace(&mut self.looks, looks);
        self.layers_changed(Layers::Look, true);
        old
    }

    /// Writes the sidecar shortly after the last edit, and makes it an undo step a second after.
    pub(super) fn schedule_save(&mut self) {
        if self.saved.is_none() {
            return;
        }
        self.timers.debounce(WRITE_SETTLE, Msg::WriteSidecar);
        self.timers.debounce(SAVE_SETTLE, Msg::SaveSidecar);
    }

    /// Saves after a pause, but not before the camera's tone curve: a sidecar with its white balance and no curve would
    /// stop "as in camera" from ever applying. Leaving the photo or closing saves anyway.
    pub(super) fn autosave(&mut self) {
        if !self.camera_pending {
            self.save_now();
        }
    }

    /// Writes the open photo's sidecar if its edits changed since it was read or written.
    pub(super) fn save_now(&mut self) {
        let Some(path) = self.path.clone().filter(|_| !self.looks_loading) else { return };
        let now = self.sidecar_state();
        if self.saved.as_ref().is_none_or(|s| *s == now) {
            return;
        }
        match now.save(&path) {
            Ok(()) => (self.saved, self.save_failed) = (Some(now), false),
            Err(e) if !std::mem::replace(&mut self.save_failed, true) => {
                self.toast(&gettext!("Cannot save the edits next to the photo: {}", e))
            }
            Err(_) => {}
        }
    }

    /// The photo's sidecar into the editor, onto a neutral grade without looks.
    pub(super) fn restore_sidecar(&mut self, sc: Sidecar) {
        (self.rating, self.label, self.meta) = (sc.rating, sc.label, sc.meta);
        self.meta_gen += 1;
        self.lens_profile = sc.lens_profile;
        self.set_offs(&sc.off);
        // Another profile re-encodes what is shown in it (GTK's dropdown echo did this).
        if let Some(p) = sc.profile.filter(|&p| p != self.profile) {
            self.profile = p;
            self.reencode_roll();
            if self.show_chart {
                self.input(Msg::Chart(true));
            }
            self.encode_photo();
        }
        self.develop = sc.develop;
        // The profile is the photo's, never the snapshot's (undo, paste): found again.
        self.update_lens(false);
        let row = crop::PRESETS
            .iter()
            .position(|(_, r)| {
                *r == sc.ratio
                    || matches!((r, sc.ratio), (Ratio::Fixed(a, b), Ratio::Fixed(c, d)) if (*a, *b) == (d, c))
            })
            .unwrap_or(0);
        self.restore_crop(sc.crop, sc.ratio, row as u32);
        self.apply_grade(sc.grade);
        self.look_blend = sc.look_blend;
        if !sc.looks.is_empty() {
            self.looks_loading = true;
            let (s, refs, generation) = (self.tx.clone(), sc.looks, self.looks_gen);
            std::thread::spawn(move || {
                let loaded = refs.into_iter().map(|r| {
                    let lut = Lut3d::load(&r.path).map(Arc::new);
                    (r, lut)
                });
                s.send(Msg::SidecarLooks(generation, loaded.collect()));
            });
        }
    }

    /// Each filmstrip frame's grade: the open photo's as edited, the others' from their sidecars.
    pub(super) fn roll_grades(&self) -> Vec<(u64, Grade)> {
        let current = self.graded();
        let loaded = self.roll.iter().filter(|it| it.encoded.is_some());
        loaded
            .map(|it| {
                // By path: while another photo loads, `active` already points at it.
                if Some(&it.path) == self.path.as_ref() {
                    return (it.id, current.clone());
                }
                let mut g = it.grade.clone();
                (g.params.input, g.params.gamut) = (current.params.input, current.params.gamut);
                (it.id, g)
            })
            .collect()
    }

    /// The filmstrip through each frame's grade, once a drag settles: the main preview never waits.
    pub(super) fn render_roll(&mut self) {
        let roll_current = self.roll.is_empty() || self.roll_sent.as_ref() == Some(&self.roll_grades());
        if roll_current && !self.gallery_visible() {
            return;
        }
        self.timers.debounce(ROLL_SETTLE, Msg::RollTick);
    }

    /// Hands the filmstrip photos there is a copy of to the GPU, and renders them.
    pub(super) fn upload_roll(&mut self) {
        let photos = self.roll.iter().filter_map(|it| Some((it.id, it.encoded.as_ref()?.1.clone()))).collect();
        self.send(Job::SetRoll(photos));
        self.roll_sent = None;
        self.send_roll();
    }

    pub(super) fn send_roll(&mut self) {
        let grades = self.roll_grades();
        if !grades.is_empty() && self.roll_sent.as_ref() != Some(&grades) {
            self.send(Job::RenderRoll(grades.clone(), self.active.map(|i| self.roll[i].id)));
            self.roll_sent = Some(grades);
        }
    }

    /// Reads the next photo the filmstrip has on screen, one at a time, and lets go of those it had
    /// long ago: however many photos, only the ones in sight weigh.
    pub(super) fn feed_roll(&mut self) {
        let mut gone = Vec::new();
        for (i, it) in self.roll.iter_mut().enumerate() {
            if it.small.is_some() && Some(i) != self.active && !self.roll_kept.contains(&it.id) {
                (it.small, it.encoded) = (None, None);
                gone.push(it.id);
            }
        }
        if !gone.is_empty() {
            gone.into_iter().for_each(|id| self.tx.shrink_image(&format!("roll/{id}")));
            self.upload_roll();
        }
        if self.roll_loading.is_some() {
            return;
        }
        // The open photo's copy comes with it.
        let mut left = self.roll.iter().enumerate().filter(|(i, it)| it.small.is_none() && Some(*i) != self.active);
        self.roll_loading = left.find(|(_, it)| self.roll_seen.contains(&it.id)).map(|(_, it)| it.path.clone());
        if let Some(path) = self.roll_loading.clone() {
            let (s, profile) = (self.tx.clone(), self.profile);
            std::thread::spawn(move || s.send(strip_copy(path, profile)));
        }
    }

    /// Re-encodes, off the main thread, the strip photos shown in another profile.
    pub(super) fn reencode_roll(&self) {
        let profile = self.profile;
        let stale: Vec<(PathBuf, Decoded)> = self
            .roll
            .iter()
            .filter(|it| it.encoded.as_ref().is_none_or(|e| e.0 != profile))
            .filter_map(|it| Some((it.path.clone(), it.small.clone()?)))
            .collect();
        if stale.is_empty() {
            return;
        }
        let s = self.tx.clone();
        std::thread::spawn(move || {
            let encoded = stale.into_iter().map(|(p, small)| (p, small.encode(profile, &Develop::default()))).collect();
            s.send(Msg::RollEncoded(profile, encoded));
        });
    }

    /// Takes photo `i` out of the strip; true if it was the one being edited.
    pub(super) fn drop_from_roll(&mut self, i: usize) -> bool {
        let gone = self.roll.remove(i);
        self.drop_image(&format!("roll/{}", gone.id));
        let was_active = self.active == Some(i);
        self.active = self.active.and_then(|a| if a > i { Some(a - 1) } else { (a < i).then_some(a) });
        self.roll_changed();
        was_active
    }

    /// Shows the match panel as the grade has it.
    pub(super) fn show_match_panel(&mut self) {
        self.ui.matching = if self.grade.params.match_amount > 0.0 { "set" } else { "empty" };
    }

    pub(super) fn cancel_match(&mut self) {
        self.match_gen += 1;
        self.show_match_panel();
    }

    pub(super) fn show_match_thumb(&mut self, reference: &Photo) {
        self.show_image("match".into(), rgba8(&reference.pixels), reference.width, reference.height, false);
    }

    /// Matches the photo on screen (as decoded, before any grading) to `reference`.
    pub(super) fn request_match(&mut self, reference: Arc<Photo>) {
        // By path: while another photo loads, `active` already points at it.
        let small = self.roll.iter().find(|it| Some(&it.path) == self.path.as_ref()).and_then(|it| it.encoded.clone());
        let source = match (small, self.active_source()) {
            (Some((profile, photo)), Some((_, shown))) if profile == *shown && !self.show_chart => photo,
            (_, Some((photo, _))) => photo.clone(),
            (_, None) => return self.toast(&no_photo_to_match()),
        };
        self.camera_job = None;
        self.match_gen += 1;
        self.ui.matching = "busy";
        let job = Job::Match { generation: self.match_gen, source, reference, input: self.grade.neutralized() };
        self.send(job);
    }

    /// After photos were added or removed.
    pub(super) fn roll_changed(&mut self) {
        // Remembered for the next start; a failed write only loses the resume.
        let roll: Vec<String> = self.roll.iter().map(|it| it.path.to_string_lossy().into_owned()).collect();
        let _ = settings::set_value(settings::ROLL, &roll.join("\n"));
        self.show_marks();
        if self.roll.len() < 2 {
            self.ui.grid = false;
        }
        self.upload_roll();
    }

    /// Adds `paths` to the filmstrip and opens `open_at`, or else the first of them.
    pub(super) fn add_to_roll(&mut self, paths: Vec<PathBuf>, open_at: Option<PathBuf>) {
        let (photos, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| is_photo(p));
        if !others.is_empty() {
            self.toast(&gettext!("{} files skipped: not JPEG, TIFF, PNG or camera RAW", others.len()));
        }
        let before = self.roll.len();
        let mut at: HashMap<PathBuf, usize> =
            self.roll.iter().enumerate().map(|(i, it)| (it.path.clone(), i)).collect();
        let mut show = None;
        for p in photos {
            match at.get(&p).copied() {
                Some(i) => show = show.or(Some(i)),
                None => {
                    show = show.or(Some(self.roll.len()));
                    at.insert(p.clone(), self.roll.len());
                    // shortcut: sidecars read on the main thread, small JSON; move to the loader if it shows.
                    let sc = Sidecar::load(&p).ok().flatten().unwrap_or_default();
                    self.roll.push(RollItem {
                        path: p.clone(),
                        grade: card_grade(&sc),
                        rating: sc.rating,
                        label: sc.label,
                        looks: Vec::new(),
                        small: None,
                        encoded: None,
                        id: self.next_roll_id,
                    });
                    self.next_roll_id += 1;
                }
            }
        }
        if let Some(p) = open_at {
            show = self.roll.iter().position(|it| it.path == p).or(show);
        }
        let open = show.filter(|&i| Some(i) != self.active || !self.has_source());
        if self.roll.len() > before {
            self.roll_changed();
        }
        if let Some(i) = open {
            match self.batch.as_mut() {
                // The batch waits for its own photo: this one opens once it ends.
                Some(b) => b.back = Some(self.roll[i].path.clone()),
                None => self.load_active(i),
            }
        }
    }

    /// Opens filmstrip photo `i` for editing (full-size decode off the main thread).
    pub(super) fn load_active(&mut self, i: usize) {
        let Some(path) = self.roll.get(i).map(|it| it.path.clone()) else { return };
        self.active = Some(i);
        self.feed_roll();
        let _ = settings::set_value(settings::LAST_PHOTO, &path.to_string_lossy());
        if let Some(dir) = path.parent() {
            let _ = settings::set_folder(settings::PHOTO_FOLDER, dir);
        }
        self.ui.canvas = if self.has_source() { "image" } else { "loading" };
        self.load_gen += 1;
        let (s, generation, profile) = (self.tx.clone(), self.load_gen, self.profile);
        // The photo last asked for: a decode queued behind others for one clicked past is skipped.
        static WANTED: AtomicU64 = AtomicU64::new(0);
        WANTED.store(generation, Ordering::Relaxed);
        std::thread::spawn(move || {
            // Headers only, before queuing behind another decode.
            s.send(Msg::SourceMeta(generation, path.clone(), meta::read(&path).map(Arc::new)));
            // One full-resolution decode at a time: each peaks above 1 GB on a 24 MP RAW.
            static FULL_DECODE: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _one = FULL_DECODE.lock().unwrap_or_else(|e| e.into_inner());
            if WANTED.load(Ordering::Relaxed) != generation {
                return; // clicked past: the strip reads its own copy
            }
            if is_raw(&path) {
                // Developed on the GPU: the strip copy comes back with it (Done::RawLoaded).
                return s.send(Msg::RawRead(generation, path.clone(), read_raw(&path).map(Arc::new)));
            }
            let r = Decoded::load(&path);
            let small = r.as_ref().map(|d| roll_copy(d, profile)).map_err(String::clone);
            s.send(Msg::RollLoaded(path.clone(), small));
            s.send(Msg::Loaded(generation, path, r));
        });
    }

    /// A photo decoded: it becomes the one edited, with its sidecar's edits.
    pub(super) fn loaded(&mut self, path: PathBuf, decoded: Decoded) {
        self.save_now(); // the previous photo's last edits
        self.opening = true;
        // Each photo has its own grade and looks: the previous one keeps its frame's.
        let left = self.replace_looks(Vec::new(), &[]);
        let graded = self.graded();
        let previous = self.path.as_ref().and_then(|p| self.roll.iter_mut().find(|it| it.path == *p));
        if let Some(it) = previous {
            it.grade = graded;
            it.looks = left;
        }
        self.apply_grade(Grade::default());
        self.look_blend = Blend::Chain;
        self.ui.picker = false;
        self.zoom = None;
        self.has_base = false;
        self.reset_crop();
        self.send(Job::SetDecoded(decoded.clone(), path.clone()));
        self.ai_masks.take_if(|s| !matches!(s, gpu::AiMasks::Downloading(..)));
        if !matches!(self.deblur, gpu::Deblur::Downloading(..)) {
            self.deblur = gpu::Deblur::Idle;
        }
        self.decoded = Some(decoded);
        self.path = Some(path.clone());
        self.develop = Develop::default();
        (self.rating, self.label, self.meta) = (0, Label::None, Default::default());
        self.meta_gen += 1;
        self.lens_profile = None;
        self.drafting = false;
        self.ui.ai_msg = None;
        // The sidecar sets the eyes itself.
        let sidecar = Sidecar::load(&path);
        #[cfg(target_os = "ios")]
        let sidecar = sidecar.map(|mut sc| {
            for r in sc.iter_mut().flat_map(|sc| &mut sc.looks) {
                r.path = settings::here(&r.path.to_string_lossy()).into();
            }
            sc
        });
        let refs = sidecar.iter().flatten().flat_map(|sc| sc.looks.clone()).collect::<Vec<_>>();
        let new = sidecar.as_ref().is_ok_and(|sc| sc.as_ref().is_none_or(Sidecar::only_rated));
        self.camera_pending = new && self.camera().is_some() && self.prefs.as_in_camera;
        match sidecar {
            Ok(Some(sc)) => self.restore_sidecar(sc),
            Ok(None) => self.set_offs(&[]),
            Err(e) => {
                self.set_offs(&[]);
                self.toast(&gettext!("Cannot read the edits saved for {}: {}", file_label(&path), e))
            }
        }
        if self.camera_pending {
            self.input(Msg::AsInCamera(CameraPart::All));
        }
        self.update_lens(false);
        // Left earlier this session: that stack is newer than the sidecar's and keeps path-less layers.
        if let Some(looks) =
            self.roll.iter().find(|it| it.path == path).map(|it| it.looks.clone()).filter(|l| !l.is_empty())
        {
            self.replace_looks(looks, &refs);
        }
        // Nothing is written until something changes from what was just read.
        self.saved = Some(self.sidecar_state());
        self.show_marks();
        self.reset_history();
        self.batch_ready();
        // Opening a photo means you want to see it.
        self.show_chart = false;
        self.encode_photo();
    }

    /// Replaces the grade (preset, undo, reset). The input decoding stays: it belongs to the photo.
    pub(super) fn apply_grade(&mut self, mut grade: Grade) {
        (grade.params.input, grade.params.gamut) = (self.grade.params.input, self.grade.params.gamut);
        self.grade = grade;
        self.editor.validate(&self.grade.masks);
        self.cancel_match();
        if self.grade.params.match_amount <= 0.0 {
            self.match_file = false;
        }
        if !self.match_file {
            self.ui.match_name = gettext("Matched by a preset");
        }
        self.sent = None;
        self.render();
    }

    pub fn match_file(&self) -> bool {
        self.match_file
    }

    pub(super) fn presets(&self) -> Vec<(Preset, PathBuf)> {
        preset::list(&settings::presets_dir())
    }

    /// The grade as seen (switched-off sections stay off), as a preset.
    pub(super) fn current_preset(&self, name: String) -> Preset {
        Preset { name, grade: self.graded().neutral_input() }
    }

    /// The LUT browser shows entry `l` with the current folder and search filters.
    pub fn gallery_shows(&self, l: &LutEntry) -> bool {
        let in_group = self.group.as_ref().is_none_or(|g| *g == l.group);
        let found = self.query.is_empty()
            || l.title.to_lowercase().contains(&self.query)
            || l.group.to_lowercase().contains(&self.query);
        in_group && found
    }

    /// A LUT the filters now hide is no longer previewed, selected or not.
    pub(super) fn hide_filtered_selection(&mut self) {
        let hidden = |i: Option<usize>| i.and_then(|i| self.luts.get(i)).is_some_and(|l| !self.gallery_shows(l));
        if hidden(self.selected) {
            self.clear_selection();
        } else if hidden(self.candidate.as_ref().map(|c| c.0)) {
            self.drop_candidate();
        }
    }

    /// Ends what takes the clicks on the photo, the crop's editing and the grey's picker: their buttons go out of sight.
    pub(super) fn let_go(&mut self) {
        self.ui.picker = false;
        self.input(Msg::CropEdit(false));
    }

    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.drop_candidate();
    }

    /// Hands the Grade page's result to the browser thumbnails; true when it changed.
    fn sync_thumb_base(&mut self) -> bool {
        let input = self.source_profile();
        // LUTs take the grade without its masks.
        let (grade, looks) = (Grade { masks: Vec::new(), ..self.graded() }, self.look_layers());
        let luts = looks
            .iter()
            .filter_map(|l| match &l.source {
                Source::Lut(lut) => Some((lut.clone(), l.intensity, l.input)),
                _ => None,
            })
            .collect();
        let key = Some(BaseKey { grade: grade.clone(), luts, input, blend: self.look_blend });
        if self.base_key == key {
            return false;
        }
        self.base_key = key;
        // An untouched grade keeps the exact direct path (no lattice round trip).
        let base = (!grade.is_neutral() || !looks.is_empty()).then(|| ThumbBase {
            grade,
            looks: self.look_stack(looks),
            input,
        });
        self.send(Job::SetThumbBase(base));
        true
    }

    /// The LUT browser is on screen: it takes the Grade tab's place.
    pub(super) fn gallery_visible(&self) -> bool {
        self.browsing && self.ui.tab == "grade"
    }

    /// Thumbnails, when the browser is on screen and what they show changed.
    pub(super) fn refresh_gallery(&mut self) {
        if self.gallery_visible() && (self.sync_thumb_base() || self.gallery_stale) {
            self.render_gallery();
        }
    }

    fn render_gallery(&mut self) {
        if self.has_source() && !self.luts.is_empty() {
            self.gallery_stale = false;
            self.gallery_gen += 1;
            self.send(Job::Gallery(self.gallery_gen, self.lut_paths.clone()));
        }
    }

    /// The LUT library scanned: the browser's cards, keeping what the user was looking at.
    pub(super) fn gallery_loaded(&mut self, luts: Vec<LutEntry>, errors: Vec<String>, truncated: bool) {
        if !errors.is_empty() {
            self.toast(&gettext!("{} files skipped: {}", errors.len(), errors.join("; ")));
        }
        let path_of = |i: usize| self.luts.get(i).map(|l| l.path.clone());
        let keep_selected = self.selected.and_then(path_of);
        let keep_candidate = self.candidate.as_ref().and_then(|c| path_of(c.0));
        let keep_group = self.group.take();
        if truncated {
            self.toast(&gettext!("Very large library: showing the first {} LUTs", MAX_LIBRARY));
        }
        let old: Vec<String> = self.frames_with("thumb/");
        for key in old {
            self.drop_image(&key);
        }
        self.group_names = luts.iter().map(|l| l.group.clone()).collect();
        self.group_names.dedup(); // sorted by group in core
        self.group = keep_group.filter(|g| self.group_names.contains(g));
        self.lut_paths = Arc::new(luts.iter().map(|l| l.path.clone()).collect());
        self.luts = luts;
        let find = |p: Option<PathBuf>| p.and_then(|p| self.luts.iter().position(|l| l.path == p));
        self.selected = find(keep_selected);
        match (find(keep_candidate), self.candidate.as_mut()) {
            (Some(i), Some(c)) => c.0 = i,
            _ => self.drop_candidate(),
        }
        self.gallery_stale = true;
        self.refresh_gallery();
    }

    /// Renders only the view on screen; the others refresh when shown.
    pub(super) fn refresh(&mut self) {
        if self.in_lab() { self.render_lab() } else { self.render() }
    }

    fn job_layer(&self, l: &LabLayer) -> Layer {
        let (source, input) = match &l.kind {
            LabKind::Lut(lut) => (Source::Lut(lut.clone()), l.input),
            LabKind::Grade => (Source::Grade(Box::new(self.graded())), self.source_profile()),
            LabKind::Convert(p) => (Source::Convert(*p), *p),
        };
        Layer { source, intensity: l.intensity, input }
    }

    pub(super) fn lab_stack(&self, input: Profile) -> Stack {
        let layers = self.lab_layers.iter().filter(|l| l.on).map(|l| self.job_layer(l)).collect();
        Stack { input, layers, blend: self.lab_blend }
    }

    pub(super) fn render_lab(&mut self) {
        if self.has_source() && !self.lab_layers.is_empty() {
            // The preview shows the stack on the current source, so its input is the source's profile.
            let job = Job::Lab { stack: self.lab_stack(self.source_profile()), split: self.split_value() };
            self.send(job);
        }
    }

    /// The open file's crop fitted to `PREVIEW_MAX` in the current profile, off the main thread.
    pub(super) fn encode_photo(&mut self) {
        let (Some(d), Some(r)) = (self.decoded.clone(), self.shown_region()) else { return };
        self.encoded = Some(r);
        // The whole photo is developed anew: the one under a zoomed view must be graded again.
        self.base_sent = None;
        if self.view_zoom().is_some() {
            self.timers.debounce(DEVELOP_SETTLE, Msg::BaseWanted);
        }
        if std::mem::replace(&mut self.encoding, true) {
            self.encode_again = true;
            return;
        }
        let profile = self.profile;
        if d.is_raw() {
            // Best also renders HiDPI canvases at their full device size.
            let max = match self.quality {
                PreviewQuality::Best => PREVIEW_MAX.max(self.canvas[0].max(self.canvas[1]) as u32),
                _ => PREVIEW_MAX,
            };
            let (width, height) = self.draft_size(Decoded::fit_size(&r, max), false);
            let develop = self.applied_develop();
            let details = self.mask_details();
            self.details_sent.clone_from(&details);
            return self.send(Job::DevelopRaw {
                details,
                generation: 0,
                region: r,
                width,
                height,
                develop,
                profile,
                view: false,
                span: rawvibes_core::view::WHOLE,
            });
        }
        let s = self.tx.clone();
        std::thread::spawn(move || {
            s.send(Msg::Encoded(profile, d.encode_fit(&r, PREVIEW_MAX, profile, &Develop::default())))
        });
    }

    /// An encode ended without a photo: the one asked for meanwhile, if any, starts.
    fn encode_ended(&mut self) {
        self.encoding = false;
        if std::mem::take(&mut self.encode_again) {
            self.encode_photo();
        }
    }

    pub fn camera(&self) -> Option<&Camera> {
        self.decoded.as_ref()?.camera()
    }

    pub(super) fn set_offs(&mut self, offs: &[Off]) {
        self.off = offs.to_vec();
        self.off.sort();
    }

    /// The development the preview and export use: `develop` without the sections switched off.
    pub(super) fn applied_develop(&self) -> Develop {
        let mut d = self.develop;
        self.off.iter().for_each(|o| {
            if let Off::Develop(p) = o {
                p.neutral(&mut d)
            }
        });
        d
    }

    /// Applies a Develop edit; re-develops only when something changed.
    pub(super) fn edit_develop(&mut self, edit: DevelopEdit) {
        let Some(cam) = self.camera().cloned() else { return };
        let mut dev = self.develop;
        let shot = cam.as_shot_kelvin_tint();
        let [k, t] = dev.wb.unwrap_or(shot);
        match edit {
            DevelopEdit::AsShot | DevelopEdit::Preset(0) => dev.wb = None,
            DevelopEdit::Preset(i) => match WB_PRESETS.get(i as usize - 1) {
                Some(&(_, k, t)) => dev.wb = Some([k, t]),
                None => return, // Custom: whatever the sliders say
            },
            DevelopEdit::Kelvin(v) => dev.wb = Some([v, t]),
            DevelopEdit::Tint(v) => dev.wb = Some([k, v]),
            DevelopEdit::Exposure(v) => dev.exposure = v,
            DevelopEdit::CameraExposure => dev.exposure = cam.baseline_ev,
            DevelopEdit::Detail(field, v) => *field(&mut dev.detail) = v,
            DevelopEdit::CaCorrect(on) => dev.detail.ca_correct = on,
            DevelopEdit::LensTca(on) => dev.detail.lens_tca = on,
            DevelopEdit::NrAi(on) => dev.detail.nr_ai = on,
            DevelopEdit::Picked(kt) => {
                dev.wb = Some(kt);
                self.ui.picker = false;
            }
            DevelopEdit::Pick(on) => {
                self.ui.picker = on;
                return;
            }
        }
        // Back on the camera's values (a reset, a pick, a preset): As shot, not a Custom copy of it.
        dev.wb = dev.wb.filter(|w| !same_wb(*w, shot));
        if dev != self.develop {
            self.develop = dev;
            self.develop_changed();
        }
    }

    /// The white balance shown: the set one, or the camera's as shot.
    pub fn kelvin_tint(&self) -> Option<[f32; 2]> {
        let cam = self.camera()?;
        Some(self.develop.wb.unwrap_or_else(|| cam.as_shot_kelvin_tint()))
    }

    /// The white-balance dropdown row: 0 As shot, then `WB_PRESETS`, then Custom.
    pub fn wb_row(&self) -> u32 {
        match self.develop.wb {
            None => 0,
            Some(kt) => WB_PRESETS
                .iter()
                .position(|&(_, k, t)| [k, t] == kt)
                .map_or(WB_PRESETS.len() as u32 + 1, |i| i as u32 + 1),
        }
    }

    /// The photo on its canvas.
    fn canvas_view(&self) -> Option<masks::View> {
        Some(masks::View::new(self.shown_region()?, self.view_zoom(), self.canvas, self.size()?))
    }

    /// The point of the oriented full-resolution image under a canvas point.
    pub(super) fn image_point(&self, p: [f32; 2]) -> Option<[f32; 2]> {
        let v = self.canvas_view()?;
        Some(v.image(p).map(|c| c * v.long))
    }

    /// The controls and curves the grading tools set: the selected mask's on its tab, else the grade's.
    pub fn look(&self) -> (&Params, &[Curve; CURVES]) {
        match self.editor.mask.filter(|_| self.in_masks()).and_then(|i| self.grade.masks.get(i)) {
            Some(f) => (&f.adjust, &f.curves),
            None => (&self.grade.params, &self.grade.curves),
        }
    }

    /// Changes them.
    pub(super) fn edit_look(&mut self, f: impl FnOnce(&mut Params, &mut [Curve; CURVES])) {
        let mask = self.in_masks().then(|| self.editor.look(&mut self.grade.masks)).flatten();
        match mask {
            Some((p, curves)) => f(p, curves),
            None => f(&mut self.grade.params, &mut self.grade.curves),
        }
        self.render();
    }

    /// Each mask's own detail, as the RAW is developed for it.
    fn mask_details(&self) -> Vec<masks::LocalDetail> {
        masks::details(&self.grade.masks)
    }

    pub fn in_masks(&self) -> bool {
        self.ui.tab == "masks"
    }

    /// Where the photo is, for the masks' tools, which are there only on their tab.
    pub fn mask_view(&self) -> Option<masks::View> {
        if !self.in_masks() || self.show_chart || self.compare || self.editing.is_some() {
            return None;
        }
        self.canvas_view()
    }

    /// The pointer on the canvas, for the masks' tools (device pixels).
    pub(super) fn mask_pointer(&mut self, e: MaskPointer) {
        let Some(v) = self.mask_view() else {
            return self.editor.leave(&self.grade.masks);
        };
        let masks = &mut self.grade.masks;
        let changed = match e {
            MaskPointer::Press { at, tol, erase } => {
                let p = v.image(at);
                let source = self.photo.as_ref().zip(self.shown_region());
                let lab = source.and_then(|((photo, profile), r)| masks::color_at(photo, &r, *profile, v.long, p));
                let masks = &mut self.grade.masks;
                self.editor.press(masks, p, tol / v.unit(), erase, || lab)
            }
            MaskPointer::Move { at, snap } => self.editor.motion(masks, v.image(at), snap),
            MaskPointer::Hover { at, tol } => {
                let cursor = self.editor.cursor(masks, v.image(at), tol / v.unit());
                self.dirty |= std::mem::replace(&mut self.mask_cursor, cursor) != cursor;
                return;
            }
            MaskPointer::Release { at, tol } => self.editor.release(masks, v.image(at), tol / v.unit()),
        };
        if changed {
            self.render();
        }
    }

    /// Loads parts of `m` into the grade and shows the match panel as set.
    fn apply_match(&mut self, m: &Match) {
        matching::apply(&mut self.grade, m);
        self.ui.matching = "set";
        self.render();
    }

    /// The develop as the camera shot it: as-shot white balance and exposure.
    pub(super) fn as_shot(&self) -> Option<Develop> {
        self.camera().map(|cam| Develop { wb: None, exposure: cam.baseline_ev, ..self.develop })
    }

    /// "As in camera": WB and exposure from the metadata plus the matched tone curve (`All`),
    /// or the full match to the camera JPEG (`Match`, computed once per file).
    pub(super) fn as_in_camera(&mut self, part: CameraPart) {
        let (Some(path), true) = (self.path.clone(), self.camera().is_some()) else { return };
        if matches!(part, CameraPart::All) {
            self.edit_develop(DevelopEdit::AsShot);
            self.edit_develop(DevelopEdit::CameraExposure);
            let (Some(d), Some(develop)) = (self.decoded.clone(), self.as_shot()) else {
                self.camera_pending = false;
                return self.batch_ready();
            };
            let library: Vec<PathBuf> = self.luts.iter().map(|l| l.path.clone()).collect();
            let cached = self.camera_jpeg.clone().filter(|c| c.0 == path).map(|c| c.1);
            let s = self.tx.clone();
            std::thread::spawn(move || {
                let (jpeg, curve) = rawvibes_core::histmatch::camera_curve(&path, cached, &d, &develop);
                s.send(Msg::CameraCurve(path.clone(), jpeg, curve));
                // The Real Time LUTs are offered in place of the curve, not on top of it.
                for l in rawvibes_core::makernote::real_time_luts(&path) {
                    let remembered = settings::value(&camera_lut_key(&l.name)).map(PathBuf::from);
                    let file = remembered
                        .filter(|p| p.is_file())
                        .or_else(|| lut::find_named(library.iter().map(PathBuf::as_path), &l.name));
                    s.send(Msg::CameraLut(path.clone(), l, file));
                }
            });
            return;
        }
        if let Some((_, m)) = self.camera_match.clone().filter(|c| c.0 == path) {
            return self.apply_match(&m);
        }
        if let Some((_, jpeg)) = self.camera_jpeg.clone().filter(|c| c.0 == path) {
            return self.input(Msg::CameraJpeg(path, Ok(jpeg)));
        }
        self.ui.matching = "busy";
        let s = self.tx.clone();
        std::thread::spawn(move || {
            let r = rawvibes_core::photo::embedded_preview(&path).map(Arc::new);
            s.send(Msg::CameraJpeg(path, r));
        });
    }

    /// The camera LUT the user found, remembered by name for the next photo with it.
    pub(super) fn camera_lut_found(&mut self, photo: PathBuf, l: CameraLut, p: PathBuf) {
        let _ = settings::set_value(&camera_lut_key(&l.name), &p.to_string_lossy());
        self.input(Msg::CameraLutAdd(photo, l, p));
    }

    /// `size` at the draft scale while a development control moves.
    fn draft_size(&self, (w, h): (u32, u32), view: bool) -> (u32, u32) {
        let k = if self.drafting || view && self.view_drafting { self.quality.draft(self.auto_draft) } else { 1.0 };
        (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1))
    }

    /// Re-develops the RAW after a Develop change: a draft now, full quality once it settles.
    pub(super) fn develop_changed(&mut self) {
        self.drafting = self.quality.draft(self.auto_draft) < 1.0;
        self.encode_photo();
        self.request_view();
        self.timers.debounce(DEVELOP_SETTLE, Msg::DevelopSettled);
        self.schedule_save();
    }

    pub(super) fn layers_mut(&mut self, which: Layers) -> &mut Vec<LabLayer> {
        match which {
            Layers::Lab => &mut self.lab_layers,
            Layers::Look => &mut self.looks,
        }
    }

    pub(super) fn push_layer(&mut self, which: Layers, kind: LabKind, input: Profile) {
        self.layers_mut(which).push(LabLayer { kind, intensity: 1.0, input, on: true, path: None });
        self.layers_changed(which, true);
    }

    /// Reads a LUT file off the main thread and adds it to `which`.
    pub(super) fn load_layer(&self, which: Layers, path: PathBuf, known: Option<(Profile, f32)>) {
        let s = self.tx.clone();
        std::thread::spawn(move || s.send(Msg::LayerLoaded(which, path.clone(), known, Lut3d::load(&path))));
    }

    /// Adds `lut` to `which`, with its input and intensity if known.
    pub(super) fn push_lut(
        &mut self,
        which: Layers,
        lut: Arc<Lut3d>,
        path: Option<PathBuf>,
        known: Option<(Profile, f32)>,
    ) {
        // Vendors name the input in the file (e.g. "…_FLog_…"): preselect it.
        let (input, intensity) = known.unwrap_or_else(|| (Profile::guess_from_name(&lut.title), 1.0));
        self.layers_mut(which).push(LabLayer { kind: LabKind::Lut(lut), intensity, input, on: true, path });
        self.layers_changed(which, true);
    }

    /// Changes layer `i` of `which`, if there is one, and shows it.
    pub(super) fn edit_layer(&mut self, which: Layers, i: usize, f: impl FnOnce(&mut LabLayer)) {
        if let Some(l) = self.layers_mut(which).get_mut(i) {
            f(l);
            self.layers_changed(which, false);
        }
    }

    pub(super) fn layers_changed(&mut self, which: Layers, structure: bool) {
        match which {
            Layers::Lab => self.render_lab(),
            Layers::Look => {
                if structure && std::mem::take(&mut self.flash_new_look) {
                    self.ui.flash_look = self.looks.len().checked_sub(1);
                    self.timers.after(std::time::Duration::from_millis(900), Msg::FlashDone);
                }
                self.show_looks();
            }
        }
    }

    /// Sends the looks, plus the previewed candidate, to the photo and the filmstrip.
    pub(super) fn show_looks(&mut self) {
        let mut layers = self.look_layers();
        if let Some((_, lut)) = self.candidate.as_ref().filter(|_| !self.off.contains(&Off::Looks)) {
            let input = Profile::guess_from_name(&lut.title);
            layers.push(Layer { source: Source::Lut(lut.clone()), intensity: 1.0, input });
        }
        self.send(Job::SetLook(self.look_stack(layers)));
        (self.sent, self.roll_sent) = (None, None);
        self.render();
    }

    /// The candidate preview off; the selection in the grid stays.
    pub(super) fn drop_candidate(&mut self) {
        self.preview_req = None;
        if self.candidate.take().is_some() {
            self.show_looks();
        }
    }

    pub(super) fn look_layers(&self) -> Vec<Layer> {
        if self.off.contains(&Off::Looks) {
            return Vec::new();
        }
        self.looks.iter().filter(|l| l.on).map(|l| self.job_layer(l)).collect()
    }

    /// Reloads the library when files appear, change or go in its folder or sub-folders.
    pub(super) fn watch_folder(&mut self, dir: &Path) {
        use notify::{EventKind, RecursiveMode, Watcher};
        let s = self.tx.clone();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            if e.is_ok_and(|e| matches!(e.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_))) {
                s.send(Msg::FolderChanged);
            }
        });
        self.watcher = watcher
            .and_then(|mut w| w.watch(dir, RecursiveMode::Recursive).map(|_| w))
            .inspect_err(|e| eprintln!("rawvibes: cannot watch {}: {e}", dir.display()))
            .ok();
    }

    /// The looks as the grade's output (Standard) feeds them.
    pub(super) fn look_stack(&self, layers: Vec<Layer>) -> Stack {
        Stack { input: Profile::Standard, layers, blend: self.look_blend }
    }

    /// Opens the export sheet on the photo open now; closes it, and says false, if there is none.
    pub(super) fn export_sheet(&mut self) -> bool {
        let crop = self.crop_region().filter(|_| !self.show_chart && self.path.is_some());
        self.ui.export.open = crop.is_some();
        let Some(crop) = crop else { return false };
        self.ui.export.roll = self.roll.iter().filter(|it| self.shows(it.rating, it.label)).count();
        self.ui.export.size = Decoded::fit_size(&crop, u32::MAX);
        self.export_frame_request();
        true
    }

    /// The open photo's export is over. A sheet still open may be another photo's, or crop's, by now.
    fn export_ended(&mut self) {
        self.exporting = None;
        self.ui.export.busy = false;
        if self.ui.export.open {
            self.export_sheet();
        }
    }

    /// Renders the frame the size estimate encodes (`Done::ExportFrame`).
    pub(super) fn export_frame_request(&mut self) {
        self.export_frame = None;
        self.export_gen += 1;
        self.ui.export.estimate = None;
        let mut grade = self.graded();
        if self.ui.export.format.is_some_and(PhotoFormat::hdr) {
            grade.params.hdr_stops = self.headroom;
        }
        if let (Some(crop), Some(size)) = (self.crop_region(), self.size()) {
            grade.params.frame(&crop, &crop, size);
        }
        self.send(Job::ExportFrame(grade));
    }

    /// The export dialog's file size: the preview-size frame encoded as exported, scaled by the pixel count.
    pub(super) fn export_estimate(&mut self) {
        let Some((w, h)) = self.crop_region().map(|c| Decoded::fit_size(&c, u32::MAX)) else { return };
        self.export_gen += 1;
        if self.ui.export.format == Some(PhotoFormat::Tiff16) {
            // Uncompressed: exact without encoding.
            self.ui.export.estimate = Some(format_size(w as u64 * h as u64 * 6));
            return;
        }
        self.ui.export.estimate = None;
        // A spin held down sends a value per tick: encode only the one it stops on.
        self.timers.after(std::time::Duration::from_millis(250), Msg::ExportEstimateRun(self.export_gen, w, h));
    }

    /// The zoom in effect: none on the test chart (the saved one returns with the photo).
    pub(super) fn view_zoom(&self) -> Option<Zoom> {
        self.zoom.filter(|_| !self.show_chart)
    }

    /// Full-resolution size of the open photo.
    pub fn size(&self) -> Option<(u32, u32)> {
        Some(self.decoded.as_ref()?.size())
    }

    /// The crop in full-resolution pixels of the open photo.
    pub(super) fn crop_region(&self) -> Option<Region> {
        let (w, h) = self.size()?;
        Some(crop::region(&if self.off.contains(&Off::Crop) { Crop::default() } else { self.crop }, w, h))
    }

    /// What the preview shows: the whole straightened frame while editing the crop, otherwise the crop.
    pub(super) fn shown_region(&self) -> Option<Region> {
        if self.editing.is_none() {
            return self.crop_region();
        }
        let (w, h) = self.size()?;
        Some(crop::region(&crop::frame(self.crop), w, h))
    }

    pub(super) fn restore_crop(&mut self, crop: Crop, ratio: Ratio, row: u32) {
        // A sidecar's or a paste's crop, fitted into this photo.
        self.crop = self.size().map_or(crop, |(w, h)| crop::clamp(crop, w, h));
        self.ratio = ratio;
        self.ratio_row = row;
    }

    pub(super) fn reset_crop(&mut self) {
        (self.editing, self.levelling) = (None, false);
        self.restore_crop(Crop::default(), Ratio::Free, 0);
    }

    /// A crop change: the preview, when what it shows moved.
    pub(super) fn crop_changed(&mut self) {
        if self.shown_region() != self.encoded {
            self.encode_photo();
        }
        self.schedule_save();
    }

    /// Largest crop of the current ratio at the current angle.
    pub(super) fn fit_crop(&mut self) {
        if let Some((w, h)) = self.size() {
            self.crop = crop::refit(self.crop, self.ratio, w, h);
        }
    }

    /// Re-renders the zoomed view (if any) at full resolution, off the main thread.
    /// Asks for the zoomed view once the messages queued now have run: a pan or a wheel burst
    /// develops the view once per flush, not once per event.
    pub(super) fn request_view(&mut self) {
        self.view_wanted = true;
    }

    pub(super) fn request_view_now(&mut self) {
        let (Some(z), Some(d), Some(crop)) = (self.view_zoom(), self.decoded.clone(), self.shown_region()) else {
            return;
        };
        let (r, w, h, span) = z.view_past(&crop, self.canvas, self.past_room);
        // Past 100% the canvas upsamples a 1:1 develop, so detail radii keep their full-resolution meaning.
        let k = (r.size[0] / w as f32).min(r.size[1] / h as f32).min(1.0);
        let (w, h) =
            self.draft_size((((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1)), true);
        self.view_gen += 1;
        let (s, generation, profile) = (self.tx.clone(), self.view_gen, self.profile);
        self.view_asked = Some((generation, r));
        if d.is_raw() {
            let details = self.mask_details();
            return self.send(Job::DevelopRaw {
                generation,
                region: r,
                width: w,
                height: h,
                develop: self.applied_develop(),
                details,
                profile,
                view: true,
                span,
            });
        }
        // shortcut: one thread per request; a scroll burst resamples views nobody sees. Pool them if it shows.
        let dev = Develop::default();
        std::thread::spawn(move || {
            s.send(Msg::ViewReady(generation, profile, d.encode_region(&r, w, h, profile, &dev), span))
        });
    }

    /// The view frame of `generation` is the one shown: its region places the masks.
    pub(super) fn view_came(&mut self, generation: u64) {
        if let Some((_, r)) = self.view_asked.filter(|a| a.0 == generation) {
            self.view_region = Some(r);
        }
    }

    pub(super) fn set_zoom(&mut self, zoom: Option<Zoom>) {
        let was = std::mem::replace(&mut self.zoom, zoom);
        if zoom.is_some() {
            self.request_view();
        } else if was.is_some() {
            // Back to the fitted photo.
            (self.view_gen, self.view_region) = (self.view_gen + 1, None);
            if let Some((img, _)) = self.active_source().cloned() {
                self.send(Job::SetPhoto(img));
                self.sent = None;
                self.render();
            }
        }
    }

    /// Where the photo frame lies on the canvas (left, top, width, height in canvas pixels) under
    /// the zoom asked for, which may be ahead of the frame's own: the canvas moves and scales it at
    /// once, and the frame made for it replaces it. None when it is the whole crop, fitted.
    pub fn photo_rect(&self) -> Option<[f32; 4]> {
        self.place(self.ui.photo_span.unwrap_or(rawvibes_core::view::WHOLE))
    }

    /// Where the whole photo ("base") lies under a zoomed view, as [`App::photo_rect`]: only while
    /// the view shown is not the one the zoom asks for (a pinch or a drag under way), since at rest
    /// its softer edge would show around the view. None without a base of this photo yet.
    pub fn base_rect(&self) -> Option<[f32; 4]> {
        let wanted = match (self.view_zoom(), self.shown_region()) {
            (Some(z), Some(crop)) => Some(z.view_past(&crop, self.canvas, self.past_room).3),
            _ => None,
        };
        let behind = self.ui.photo_span.is_some() && self.ui.photo_span != wanted;
        self.place(rawvibes_core::view::WHOLE).filter(|_| self.has_base && behind)
    }

    fn place(&self, span: [f32; 4]) -> Option<[f32; 4]> {
        let zoom = self.view_zoom();
        if zoom.is_none() && self.ui.photo_span.is_none() {
            return None;
        }
        let crop = self.shown_region()?;
        let z = zoom.unwrap_or(Zoom { scale: Zoom::fit_scale(&crop, self.canvas), center: [0.5, 0.5] });
        Some(z.place(span, &crop, self.canvas))
    }

    /// The zoom as a percentage of the photo's pixels.
    pub fn zoom_percent(&self) -> f32 {
        let scale = match (self.zoom, self.shown_region()) {
            (Some(z), _) => z.scale,
            (None, Some(r)) => Zoom::fit_scale(&r, self.canvas),
            (None, None) => 1.0,
        };
        100.0 / scale
    }

    pub(super) fn on_zoom(&mut self, cmd: ZoomCmd) {
        let zoomable = !self.show_chart && !self.in_lab() && self.editing.is_none();
        let Some(crop) = self.shown_region().filter(|_| zoomable) else { return };
        let canvas = self.canvas;
        let middle = canvas.map(|v| v / 2.0);
        let scale = self.zoom.map_or_else(|| Zoom::fit_scale(&crop, canvas), |z| z.scale);
        let at = |s: f32, p: [f32; 2]| Zoom::zoom_at(self.zoom, s, p, &crop, canvas);
        let zoom = match cmd {
            ZoomCmd::Fit => None,
            ZoomCmd::Actual => at(1.0, middle),
            ZoomCmd::In => at(scale / std::f32::consts::SQRT_2, middle),
            ZoomCmd::Out => at(scale * std::f32::consts::SQRT_2, middle),
            // One wheel notch is a √2 step; touchpads scroll in fractions of it.
            ZoomCmd::Scroll { dy, at: p } => at(scale * 2f32.powf(dy as f32 / 2.0), p),
            // Two quick presses on a mask's handle, or of the brush.
            ZoomCmd::Toggle(_) if self.editor.is_dragging() => return,
            ZoomCmd::Toggle(p) => self.zoom.map_or_else(|| at(1.0, p), |_| None),
            // The primary button drags the before/after split while comparing.
            ZoomCmd::Pan { button: 1, .. } if self.compare || self.editor.is_dragging() => return,
            ZoomCmd::Pan { d, .. } => self.zoom.map(|z| z.pan(d, &crop, canvas)),
        };
        if zoom != self.zoom {
            // As a slider's drag: a draft while the view moves, full quality once it rests.
            if zoom.is_some() {
                self.view_drafting = self.quality.draft(self.auto_draft) < 1.0;
                self.timers.debounce(DEVELOP_SETTLE, Msg::ViewSettled);
            }
            self.set_zoom(zoom);
        }
    }

    pub(super) fn on_gpu(&mut self, done: Done) {
        match done {
            Done::Failed(e) => {
                // The job died with its worker state: an export in progress never reports back.
                // Nor is there a photo to ask an open sheet's figures of.
                if self.exporting.take().is_some() {
                    self.ui.export.busy = false;
                }
                // Nor does a develop: every photo opened next would wait for it.
                self.encode_ended();
                // Nor does the photo a batch was waiting for.
                self.batch_stop();
                self.toast(&gettext!("GPU error: {}", e))
            }
            Done::Graded { width, height, rgba, hdr, scopes, span } => {
                // A frame alone publishes no state (`frame_only`): a new span must, in the same publish as its frame.
                let span = Some(span).filter(|s| *s != rawvibes_core::view::WHOLE);
                if span != self.ui.photo_span {
                    self.ui.photo_span = span;
                    self.dirty = true;
                }
                // The HDR rendition goes to the HDR surface; the SDR one always backs the canvas.
                if let Some(hdr) = hdr.filter(|_| self.hdr_preview) {
                    self.show_image("hdr".into(), hdr, width, height, true);
                }
                self.show_image("photo".into(), rgba, width, height, false);
                let Some(Scopes { histogram, waveform, vectorscope }) = scopes else { return };
                self.show_image("hist".into(), histogram, HIST_W as u32, HIST_H as u32, false);
                self.show_image("wave".into(), waveform, HIST_W as u32, HIST_H as u32, false);
                self.show_image("vec".into(), vectorscope, VEC_SIZE as u32, VEC_SIZE as u32, false);
            }
            Done::Base { width, height, rgba } => {
                self.dirty |= !self.has_base;
                self.has_base = true;
                self.show_image("base".into(), rgba, width, height, false);
            }
            Done::Lab { width, height, rgba } => {
                self.show_image("lab".into(), rgba, width, height, false);
            }
            Done::Thumb { generation, index, width, height, rgba } => {
                if generation == self.gallery_gen && index < self.luts.len() {
                    self.show_image(format!("thumb/{index}"), rgba, width, height, false);
                }
            }
            Done::Exported(Ok(p)) => {
                self.toast(&gettext!("LUT saved: {}", file_label(&p)));
                self.written = Some(p);
            }
            Done::Exported(Err(e)) => self.toast(&gettext!("Export failed: {}", e)),
            Done::ExportProgress(f) => {
                // A batch shows its own progress: the photos done plus this one's part.
                let f = self.batch.as_ref().map_or(f, |b| ((b.total - b.left.len() - 1) as f32 + f) / b.total as f32);
                self.ui.export.progress = f;
            }
            Done::ExportFrame(frame) => {
                self.export_frame = Some(Arc::new(frame));
                self.export_estimate();
            }
            Done::PhotoExported(r) if self.batch.is_some() => {
                self.exporting = None;
                match r {
                    Ok(Some(_)) => {}
                    Ok(None) => return self.batch_stop(),
                    Err(e) => {
                        let name = self.path.as_deref().map(file_label).unwrap_or_default();
                        if let Some(b) = self.batch.as_mut() {
                            b.failed.push(format!("{name}: {e}"));
                        }
                    }
                }
                self.batch_next();
            }
            Done::PhotoExported(r) => {
                if matches!(r, Ok(Some(_))) {
                    self.ui.export.open = false;
                }
                self.export_ended();
                match r {
                    Ok(Some(p)) => {
                        self.toast(&gettext!("Photo saved: {}", file_label(&p)));
                        self.written = Some(p);
                    }
                    Ok(None) => self.toast(&gettext("Export stopped")),
                    Err(e) => self.toast(&gettext!("Export failed: {}", e)),
                }
            }
            Done::RollFrame { id, width, height, rgba } => {
                if self.roll.iter().any(|it| it.id == id) {
                    self.show_image(format!("roll/{id}"), rgba, width, height, false);
                }
            }
            Done::RawLoaded(generation, path, r) => {
                // The strip copy always; `Loaded` drops itself when a newer open superseded it.
                let small = r.as_ref().map(|d| roll_copy(d, self.profile)).map_err(String::clone);
                self.input(Msg::RollLoaded(path.clone(), small));
                self.input(Msg::Loaded(generation, path, r));
            }
            Done::Developed { view: false, profile, photo: Some(photo), cost, .. } => {
                // Smoothed: one frame can be slow for reasons that pass.
                self.frame_cost = if self.frame_cost > 0.0 { 0.7 * self.frame_cost + 0.3 * cost } else { cost };
                if let Some(r) = self.shown_region() {
                    let (w, h) = Decoded::fit_size(&r, PREVIEW_MAX);
                    self.auto_draft = auto_draft(self.frame_cost, w * h);
                }
                self.input(Msg::Encoded(profile, photo))
            }
            Done::Developed { view: false, .. } => self.encode_ended(),
            Done::Developed { view: true, generation, profile, .. } => {
                // The GPU holds it now, whether it is still wanted or not.
                self.view_came(generation);
                let shown = self.photo.as_ref().map(|p| p.1);
                if generation == self.view_gen && self.view_zoom().is_some() && shown == Some(profile) {
                    self.sent = None;
                    self.render();
                }
            }
            Done::AiProgress(g, f) if g == self.load_gen && self.develop.detail.nr_ai => {
                (self.ui.ai_fraction, self.ui.ai_busy, self.ui.ai_msg) = (f, true, None);
            }
            Done::AiReady(g) if g == self.load_gen => {
                self.ui.ai_busy = false;
                self.input(Msg::AiReady);
            }
            Done::AiFailed(g, e) if g == self.load_gen => {
                self.ui.ai_busy = false;
                self.ui.ai_msg = Some(gettext!("AI noise reduction unavailable: {}", e));
            }
            Done::Deblur(s) => {
                if matches!(s, gpu::Deblur::Ready) {
                    self.input(Msg::AiReady);
                }
                self.deblur = s;
            }
            Done::AiMasks(s) => {
                let again = matches!(s, gpu::AiMasks::Ready | gpu::AiMasks::NotFound(_));
                self.ai_masks = Some(s);
                if again {
                    (self.sent, self.roll_sent) = (None, None);
                    self.render();
                }
            }
            Done::AiProgress(..) | Done::AiReady(_) | Done::AiFailed(..) => {}
            Done::Sampled(c) => match self.camera().and_then(|cam| cam.neutral_for(c)) {
                Some(kt) => self.input(Msg::Develop(DevelopEdit::Picked(kt))),
                None => self.toast(&gettext("Pick a grey area that is not too dark or too bright")),
            },
            Done::Matched(generation, _) if generation != self.match_gen => {}
            Done::Matched(_, m) => {
                if let Some(path) = self.camera_job.take() {
                    self.camera_match = Some((path, m.clone()));
                }
                self.apply_match(&m);
            }
        }
    }
}

/// Display-encoded float pixels as RGBA8, for thumbnails.
fn rgba8(pixels: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    out.extend(pixels.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)));
    out
}

/// The filmstrip's small copy of `path`, decoded at strip size.
pub(super) fn strip_copy(path: PathBuf, profile: Profile) -> Msg {
    let small = Decoded::load_max(&path, Some(ROLL_PX)).map(|d| roll_copy(&d, profile));
    Msg::RollLoaded(path, small)
}

/// Two white balances the sliders cannot tell apart (Kelvin and tint to a thousandth).
fn same_wb(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}
