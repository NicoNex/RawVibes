//! The Metadata tab: what the camera recorded (read only) and the photo's own
//! title, keywords, rights and location, saved in its sidecar.

use std::cell::RefCell;
use std::rc::Rc;

use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{ComponentSender, adw, gtk};

use rawvibes_core::meta::{RawMetadata, Shot};
use rawvibes_core::sidecar::Meta;

use crate::{App, Msg, gettext, vbox};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaField {
    Title,
    Caption,
    Keywords,
    Creator,
    Copyright,
    City,
    Country,
}

pub struct MetaUi {
    pub root: gtk::Box,
    /// The shot card: camera · lens, then exposure, focal length, date, location.
    camera: [gtk::Label; 5],
    fields: Vec<(MetaField, adw::EntryRow, String)>,
    /// Keywords as chips, the entry that adds them, and the list they show.
    chips: gtk::FlowBox,
    keywords: Rc<RefCell<Vec<String>>>,
    sender: ComponentSender<App>,
    /// What the export will carry, with a link to Preferences.
    export_note: gtk::Label,
}

pub(crate) fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

/// A dim caption over a value, as in the shot card.
fn fact(grid: &gtk::Grid, title: &str, col: i32, row: i32, width: i32) -> gtk::Label {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    b.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    let v = gtk::Label::builder().label("—").xalign(0.0).wrap(true).selectable(true).build();
    b.append(&v);
    grid.attach(&b, col, row, width, 1);
    v
}

impl MetaUi {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let root = vbox(6);
        let grid = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(10)
            .column_homogeneous(true)
            .css_classes(["shot-card"])
            .build();
        let headline = fact(&grid, &gettext("Shot"), 0, 0, 2);
        headline.add_css_class("heading");
        let camera = [
            headline,
            fact(&grid, &gettext("Exposure"), 0, 1, 1),
            fact(&grid, &gettext("Focal length"), 1, 1, 1),
            fact(&grid, &gettext("Taken"), 0, 2, 1),
            fact(&grid, &gettext("GPS location"), 1, 2, 1),
        ];
        root.append(&grid);
        let keywords: Rc<RefCell<Vec<String>>> = Rc::default();
        let chips =
            gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(6).row_spacing(6).build();
        let mut fields = Vec::new();
        for (heading, group) in [
            (
                gettext("Description"),
                &[(MetaField::Title, gettext("Title")), (MetaField::Caption, gettext("Caption"))][..],
            ),
            (
                gettext("Rights"),
                &[(MetaField::Creator, gettext("Creator")), (MetaField::Copyright, gettext("Copyright"))],
            ),
            (gettext("Location"), &[(MetaField::City, gettext("City")), (MetaField::Country, gettext("Country"))]),
        ] {
            root.append(&crate::phase_label(&heading));
            let l = list();
            for (f, title) in group {
                let row = adw::EntryRow::builder().title(title.as_str()).build();
                let (snd, f) = (sender.clone(), *f);
                row.connect_changed(move |r| snd.input(Msg::MetaEdit(f, r.text().into())));
                l.append(&row);
                fields.push((f, row, title.clone()));
            }
            if fields.len() == 2 {
                // Keywords: chips that a click removes, and an entry that adds (commas split).
                let kw = vbox(6);
                kw.set_margin_top(8);
                kw.set_margin_bottom(8);
                kw.set_margin_start(12);
                kw.set_margin_end(12);
                kw.append(
                    &gtk::Label::builder()
                        .label(gettext("Keywords"))
                        .xalign(0.0)
                        .css_classes(["caption", "dim-label"])
                        .build(),
                );
                kw.append(&chips);
                let add =
                    gtk::Entry::builder().placeholder_text(gettext("Add keywords…")).css_classes(["flat"]).build();
                let (snd, k) = (sender.clone(), keywords.clone());
                add.connect_activate(move |e| {
                    let mut all = k.borrow().clone();
                    all.extend(parse_keywords(&e.text()).into_iter().filter(|w| !k.borrow().contains(w)));
                    e.set_text("");
                    snd.input(Msg::MetaEdit(MetaField::Keywords, all.join(", ")));
                });
                kw.append(&add);
                l.append(&gtk::ListBoxRow::builder().child(&kw).activatable(false).build());
            }
            root.append(&l);
        }
        let export_note = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .use_markup(true)
            .css_classes(["caption", "dim-label"])
            .margin_top(8)
            .build();
        let snd = sender.clone();
        export_note.connect_activate_link(move |_, _| {
            snd.input(Msg::Preferences);
            glib::Propagation::Stop
        });
        root.append(&export_note);
        Self { root, camera, fields, chips, keywords, sender: sender.clone(), export_note }
    }

    /// What the export carries: the policy's `name` and what that means.
    pub fn show_policy(&self, name: &str, hint: &str) {
        let (name, hint) = (glib::markup_escape_text(name), glib::markup_escape_text(hint));
        let prefs = glib::markup_escape_text(&gettext("Preferences"));
        self.export_note.set_markup(&gettext!(
            "On export: <b>{}</b> — {}. <a href=\"prefs\">{}</a>",
            name,
            hint,
            prefs
        ));
    }

    /// The camera's facts of the open photo; dashes when it recorded none.
    pub fn show_camera(&self, src: Option<&RawMetadata>) {
        let location = src.map(|s| {
            if s.exif.gps.as_ref().is_some_and(|g| g.gps_latitude.is_some()) {
                gettext("Recorded")
            } else {
                gettext("None")
            }
        });
        let facts = src.map(Shot::of).unwrap_or_default();
        let all = [facts.gear, facts.exposure, facts.focal, facts.taken, location.unwrap_or_default()];
        for (label, v) in self.camera.iter().zip(&all) {
            label.set_label(if v.is_empty() { "—" } else { v });
        }
    }

    /// Shows `m`; Creator and Copyright name the Preferences' default they fall back to.
    pub fn set(&self, m: &Meta, defaults: &Meta) {
        if *self.keywords.borrow() != m.keywords {
            *self.keywords.borrow_mut() = m.keywords.clone();
            self.chips.remove_all();
            for k in &m.keywords {
                let chip = gtk::Button::builder()
                    .label(format!("{k}  ✕"))
                    .tooltip_text(gettext!("Remove “{}”", k))
                    .css_classes(["pill", "keyword"])
                    .build();
                let (snd, all, k) = (self.sender.clone(), m.keywords.clone(), k.clone());
                chip.connect_clicked(move |_| {
                    let left: Vec<String> = all.iter().filter(|w| **w != k).cloned().collect();
                    snd.input(Msg::MetaEdit(MetaField::Keywords, left.join(", ")));
                });
                self.chips.append(&chip);
            }
        }
        for (f, row, title) in &self.fields {
            let text = slot(&mut m.clone(), *f).map_or_else(|| m.keywords.join(", "), |s| s.clone());
            if row.text() != text {
                row.set_text(&text);
            }
            let fallback = match f {
                MetaField::Creator => &defaults.creator,
                MetaField::Copyright => &defaults.copyright,
                _ => "",
            };
            row.set_title(&if fallback.is_empty() {
                title.clone()
            } else {
                gettext!("{} (empty: {})", title, fallback)
            });
        }
    }
}

/// The text field `f` edits; `None` for the keyword list.
fn slot(m: &mut Meta, f: MetaField) -> Option<&mut String> {
    Some(match f {
        MetaField::Title => &mut m.title,
        MetaField::Caption => &mut m.caption,
        MetaField::Creator => &mut m.creator,
        MetaField::Copyright => &mut m.copyright,
        MetaField::City => &mut m.city,
        MetaField::Country => &mut m.country,
        MetaField::Keywords => return None,
    })
}

/// Puts `text` in `f` of `m`; false when it already held it (an echo of `set`).
pub fn apply(m: &mut Meta, f: MetaField, text: &str) -> bool {
    match slot(m, f) {
        Some(s) if s != text => *s = text.to_string(),
        Some(_) => return false,
        None => {
            let k = parse_keywords(text);
            if k == m.keywords {
                return false;
            }
            m.keywords = k;
        }
    }
    true
}

/// Keywords typed comma-separated, trimmed, empty ones dropped.
pub fn parse_keywords(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|k| !k.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_split_and_trim() {
        assert_eq!(parse_keywords(" mare, luce ,,alba "), ["mare", "luce", "alba"]);
        assert!(parse_keywords("  ").is_empty());
    }
}
