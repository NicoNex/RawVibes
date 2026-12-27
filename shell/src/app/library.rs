//! The library: a folder's photos, to pick the ones to edit.

use std::path::Path;

use rawvibes_core::library::{Act, Ask, Listing, Thumb};

use super::*;

#[derive(Debug)]
pub enum LibraryMsg {
    Act(Act),
    Listed(Listing),
    Thumb(Ask, Option<Thumb>),
    /// Stars of a photo; `true` clears them when it has as many (a star clicked twice).
    Rate(usize, u8, bool),
    /// The photos in sight in the grid.
    Seen(usize, usize),
    /// From the editor: the folder of the photo open there.
    Show,
    /// Asks for a folder.
    Choose,
    /// To the editor: with the photos picked, or the last session's.
    Edit,
    Session,
    /// Where RawVibes was closed: the editor's photos or the library's folder; asks for one if neither is left and
    /// the flag is `true`.
    Resume(bool),
}

/// The photos being edited when RawVibes was closed (files since moved are skipped).
pub fn last_session() -> Vec<PathBuf> {
    let roll = settings::value(settings::ROLL).unwrap_or_default();
    roll.lines().map(PathBuf::from).filter(|p| p.is_file()).collect()
}

/// The key of a thumbnail's frame.
fn key(id: &str, big: bool) -> String {
    format!("{}/{id}", if big { "large" } else { "small" })
}

impl App {
    pub(super) fn on_library(&mut self, m: LibraryMsg) {
        match m {
            LibraryMsg::Act(a) => self.library_act(a),
            LibraryMsg::Listed(l) => self.library.listed(l),
            LibraryMsg::Thumb(ask, thumb) => {
                if let Some((id, big)) = self.thumbs.keep(&ask) {
                    self.drop_image(&key(&id, big));
                }
                if let Some(t) = thumb {
                    self.library.seen(&ask, &t);
                    // Its line under the photo shown large.
                    let large = self.library.preview.and_then(|i| self.library.photo(i));
                    self.dirty |= ask.big && large.is_some_and(|e| e.id == ask.id);
                    self.show_image(key(&ask.id, ask.big), t.rgba, t.width, t.height, false);
                }
                return;
            }
            LibraryMsg::Seen(from, to) => {
                self.library_seen = (from, to);
                return self.thumbs.want(self.library.needs(from, to));
            }
            LibraryMsg::Show => {
                self.let_go();
                self.save_now(); // the stars it shows
                self.library.selected = self.roll.iter().map(|it| it.path.clone()).collect();
                self.library.preview = None;
                self.library.reveal.clone_from(&self.path);
                // Where the photo being edited is from.
                let dir = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_owned);
                match dir.filter(|d| Some(d) != self.library.dir.as_ref()) {
                    Some(dir) => self.library_act(Act::Open(dir)),
                    None => self.library_act(Act::Reload),
                }
                self.ui.library = true;
            }
            LibraryMsg::Choose => {
                let folder = self.library.dir.clone().or_else(|| settings::folder(settings::LIBRARY_FOLDER));
                let options = serde_json::json!({ "title": gettext("Which folder?"), "folder": folder });
                return self.ask("folder", options, |a| Some(Msg::Library(LibraryMsg::Act(Act::Open(a.path()?)))));
            }
            LibraryMsg::Edit => {
                let paths = self.library.chosen();
                if !paths.is_empty() {
                    self.ui.library = false;
                    self.set_roll(paths);
                }
                return;
            }
            LibraryMsg::Rate(i, n, toggle) => {
                let Some(e) = self.library.photo(i) else { return };
                let (path, n) = (e.path.clone(), if toggle && e.rating == n { 0 } else { n.min(5) });
                // The editor writes the sidecar of the photo it has open.
                if self.path.as_ref() == Some(&path) {
                    self.rating = n;
                    self.schedule_save();
                } else if let Err(e) = Sidecar::rate(&path, n) {
                    return self.toast(&gettext!("Cannot save the stars next to the photo: {}", e));
                }
                if let Some(it) = self.roll.iter_mut().find(|it| it.path == path) {
                    it.rating = n;
                }
                self.show_marks();
                self.library.rated(i, n);
            }
            LibraryMsg::Session => {
                let last = settings::value(settings::LAST_PHOTO).map(PathBuf::from);
                return self.input(Msg::RollAddPaths(last_session(), last));
            }
            LibraryMsg::Resume(pick) => {
                let session = last_session();
                let library = session.is_empty() || settings::flag(settings::IN_LIBRARY, false);
                match settings::folder(settings::LIBRARY_FOLDER).filter(|_| library) {
                    Some(dir) => {
                        self.library.selected = session;
                        self.library_act(Act::Open(dir));
                    }
                    None if session.is_empty() => {
                        return if pick {
                            self.on_library(LibraryMsg::Choose)
                        };
                    }
                    None => return self.on_library(LibraryMsg::Session),
                }
            }
        }
        if let Some(i) = self.library.reveal() {
            self.library_reveal = (i, self.library_reveal.1 + 1);
        }
        self.thumbs.want(self.library.needs(self.library_seen.0, self.library_seen.1));
    }

    fn library_act(&mut self, a: Act) {
        let (dir, order) = (self.library.dir.clone(), self.library.order);
        if let Some(task) = self.library.act(a) {
            let s = self.tx.clone();
            std::thread::spawn(move || task.run(|l| s.send(Msg::Library(LibraryMsg::Listed(l)))));
        }
        if self.library.order != order {
            self.saved_setting(settings::set_value(settings::LIBRARY_ORDER, &self.library.order.to_json()));
        }
        if let Some(d) = self.library.dir.clone().filter(|d| Some(d) != dir.as_ref()) {
            self.saved_setting(settings::set_folder(settings::LIBRARY_FOLDER, &d));
        }
    }

    /// The filmstrip holds `paths` and nothing else.
    fn set_roll(&mut self, paths: Vec<PathBuf>) {
        self.save_now();
        let keep: std::collections::HashSet<&PathBuf> = paths.iter().collect();
        let open = self.active.map(|i| self.roll[i].path.clone()).filter(|p| keep.contains(p));
        let (kept, gone): (Vec<_>, Vec<_>) = self.roll.drain(..).partition(|it| keep.contains(&it.path));
        self.roll = kept;
        self.active = open.as_ref().and_then(|p| self.roll.iter().position(|it| it.path == *p));
        if !gone.is_empty() {
            gone.iter().for_each(|it| self.drop_image(&format!("roll/{}", it.id)));
            self.roll_changed();
        }
        self.add_to_roll(paths, open);
    }
}
