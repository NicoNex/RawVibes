//! The library: a folder's photos, to pick the ones to edit, as a grid or one at a time.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use rawvibes_core::library::{Act, Ask, Entry, Kind, Library, Listing, Sort, Thumb, name};
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib};
use relm4::{ComponentSender, adw, gtk};

use crate::filmstrip::{show_stars, star_row};
use crate::{App, Msg, display_color, gettext, header_button, texture, vbox};

#[derive(Debug)]
pub enum LibraryMsg {
    Act(Act),
    Listed(Listing),
    Thumb(Ask, Option<Thumb>),
    /// Stars of a photo, or of the one shown large; `true` clears them when it has as many (a star clicked twice).
    Rate(Option<usize>, u8, bool),
    /// The photos in sight in the grid.
    Seen(usize, usize),
    /// From the editor: the folder of the photo open there.
    Show,
    /// Asks for a folder.
    Choose,
    /// To the editor: with the photos picked, or the last session's.
    Edit,
    Session,
}

#[derive(Clone, PartialEq)]
enum What {
    Folder(PathBuf),
    /// By id.
    Photo(String),
}

/// A folder or a photo of the grid.
struct Tile {
    what: What,
    name: String,
    /// The photo's place among those shown.
    index: usize,
    picked: Cell<bool>,
    rating: Cell<u8>,
    frame: RefCell<Option<gdk::Texture>>,
    /// Its widgets, near enough to the part in sight to have any.
    seat: RefCell<Option<Seat>>,
}

struct Seat {
    cell: gtk::Overlay,
    pic: gtk::Picture,
    stars: gtk::Label,
}

impl Tile {
    fn show(&self) {
        let seat = self.seat.borrow();
        let Some(Seat { cell, pic, stars }) = &*seat else { return };
        pic.set_paintable(self.frame.borrow().as_ref());
        set_class(cell, "picked", self.picked.get());
        set_class(stars, "rated", self.rating.get() > 0);
        let lit = self.rating.get() as usize;
        stars.set_label(&("★".repeat(lit) + &"☆".repeat(5 - lit)));
        cell.update_state(&[gtk::accessible::State::Selected(Some(self.picked.get()))]);
    }
}

fn set_class(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on { w.add_css_class(class) } else { w.remove_css_class(class) }
}

pub struct LibraryUi {
    pub root: adw::ToolbarView,
    pages: gtk::Stack,
    crumbs: gtk::Box,
    up: gtk::Button,
    open: gtk::Button,
    /// From one photo to the grid.
    leave: gtk::Button,
    tools: gtk::Box,
    kind: gtk::DropDown,
    sort: gtk::DropDown,
    descending: gtk::ToggleButton,
    count: gtk::Label,
    clear: gtk::Button,
    edit: gtk::Button,
    grid: gtk::GridView,
    store: gio::ListStore,
    empty: adw::StatusPage,
    /// The folder the grid shows, and its tiles: the folders, then the photos.
    dir: Option<PathBuf>,
    tiles: Vec<Rc<Tile>>,
    frames: HashMap<(String, bool), gdk::Texture>,
    large: gtk::Picture,
    /// Takes the shape of the photo shown large, for what marks it as picked to be around it.
    fitted: gtk::AspectFrame,
    framed: gtk::Overlay,
    stars: Vec<gtk::Button>,
    large_name: gtk::Label,
    /// How it was shot.
    shot: gtk::Label,
    pick: gtk::ToggleButton,
    step: [gtk::Button; 2],
    /// The controls are being set: nothing was chosen.
    syncing: Rc<Cell<bool>>,
}

fn kind_name(k: Kind) -> String {
    match k {
        Kind::All => gettext("All photos"),
        Kind::Raw => gettext("RAW only"),
        Kind::Other => gettext("JPEG and others"),
    }
}

fn sort_name(s: Sort) -> String {
    match s {
        Sort::Name => gettext("Name"),
        Sort::Taken => gettext("Date taken"),
        Sort::Modified => gettext("Date modified"),
        Sort::Rating => gettext("Stars"),
        Sort::Type => gettext("Type"),
        Sort::Size => gettext("Size"),
    }
}

/// The button to the editor, for `n` photos.
fn edit_label(n: usize) -> String {
    match n {
        0 => gettext("Edit"),
        1 => gettext("Edit 1 photo"),
        n => gettext!("Edit {} photos", n),
    }
}

/// The grid's columns until its width is known, and how wide one is at least.
const COLUMNS: u32 = 5;
const COLUMN: f64 = 232.0;

fn act(a: Act) -> Msg {
    Msg::Library(LibraryMsg::Act(a))
}

fn pill(label: &str, sender: &ComponentSender<App>, msg: impl Fn() -> Msg + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(label).css_classes(["pill"]).halign(gtk::Align::Center).build();
    b.child().and_downcast::<gtk::Label>().inspect(|l| l.set_ellipsize(gtk::pango::EllipsizeMode::Middle));
    let s = sender.clone();
    b.connect_clicked(move |_| s.input(msg()));
    b
}

fn dropdown(names: Vec<String>, label: &str) -> gtk::DropDown {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let d = gtk::DropDown::from_strings(&names);
    d.update_property(&[gtk::accessible::Property::Label(label)]);
    d.set_tooltip_text(Some(label));
    d
}

impl LibraryUi {
    /// `last` is the folder open when RawVibes was closed, `session` how many photos were being edited then.
    pub fn new(sender: &ComponentSender<App>, last: Option<PathBuf>, session: usize) -> Self {
        // ---------------- start
        let start = vbox(12);
        let choose = pill(&gettext("Open Folder…"), sender, || Msg::Library(LibraryMsg::Choose));
        choose.add_css_class("suggested-action");
        start.append(&choose);
        if let Some(dir) = last {
            start.append(&pill(&gettext!("Open “{}”", name(&dir)), sender, move || act(Act::Open(dir.clone()))));
        }
        if session > 0 {
            let label = gettext!("Last session: {} photos", session);
            start.append(&pill(&label, sender, || Msg::Library(LibraryMsg::Session)));
        }
        let start = adw::StatusPage::builder()
            .icon_name("folder-pictures-symbolic")
            .title(gettext("Which folder?"))
            .description(gettext("Choose a folder, then the photos in it to edit."))
            .child(&start)
            .build();

        // ---------------- the grid
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let grid = gtk::GridView::builder()
            .model(&gtk::NoSelection::new(Some(store.clone())))
            .factory(&factory(sender))
            .min_columns(1)
            .max_columns(COLUMNS)
            .build();
        grid.update_property(&[gtk::accessible::Property::Label(&gettext("Photos"))]);
        let (s, model) = (sender.clone(), store.clone());
        grid.connect_activate(move |_, i| {
            if let Some(t) = model.item(i).as_ref().and_then(tile) {
                s.input(act(match &t.what {
                    What::Folder(dir) => Act::Open(dir.clone()),
                    What::Photo(..) => Act::Preview(Some(t.index)),
                }));
            }
        });
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&grid)
            .css_classes(["library"])
            .vexpand(true)
            .build();
        // No more columns than fit: GTK keeps dozens of rows of as many as it may have, and lays out them all.
        let g = grid.clone();
        scroll.hadjustment().connect_page_size_notify(move |a| {
            let (g, n) = (g.clone(), ((a.page_size() - 24.0) / COLUMN).max(1.0) as u32);
            if n != g.max_columns() {
                // Not while it is being laid out.
                glib::idle_add_local_once(move || g.set_max_columns(n));
            }
        });
        // What is in sight, for only that to be read.
        let (adj, model, s) = (scroll.vadjustment(), store.clone(), sender.clone());
        let last = Cell::new((0, 0));
        let report = Rc::new(move |adj: &gtk::Adjustment| {
            let (n, upper) = (model.n_items() as f64, adj.upper().max(1.0));
            let folders = model.iter::<glib::BoxedAnyObject>().flatten().take_while(is_folder).count();
            // A row more on either side.
            let at = |y: f64| ((y / upper * n).max(0.0) as usize).saturating_sub(folders);
            let row = adj.page_size() / 3.0;
            let seen = (at(adj.value() - row), at(adj.value() + adj.page_size() + row) + 1);
            if adj.page_size() > 0.0 && last.replace(seen) != seen {
                s.input(Msg::Library(LibraryMsg::Seen(seen.0, seen.1)));
            }
        });
        let r = report.clone();
        adj.connect_changed(move |a| r(a));
        adj.connect_value_changed(move |a| report(a));
        let empty = adw::StatusPage::builder().icon_name("image-x-generic-symbolic").build();

        // ---------------- one photo, large
        let large = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .focusable(true)
            .hexpand(true)
            .vexpand(true)
            .build();
        let framed = gtk::Overlay::builder().child(&large).css_classes(["library-photo"]).build();
        framed.add_overlay(&check(sender, Act::ToggleShown));
        let fitted = gtk::AspectFrame::builder()
            .child(&framed)
            .obey_child(false)
            .margin_top(16)
            .margin_start(16)
            .margin_end(16)
            .margin_bottom(108) // the bar below, and the line above it
            .build();
        let photo = gtk::Overlay::builder().child(&fitted).css_classes(["canvas"]).build();
        let step = [
            ("go-previous-symbolic", gettext("Previous photo (Left)"), gtk::Align::Start, -1),
            ("go-next-symbolic", gettext("Next photo (Right)"), gtk::Align::End, 1),
        ]
        .map(|(icon, tip, side, n)| {
            let b = header_button(icon, &tip, move || act(Act::Step(n)), sender);
            b.set_css_classes(&["osd", "circular"]);
            b.set_halign(side);
            b.set_valign(gtk::Align::Center);
            b.set_margin_start(16);
            b.set_margin_end(16);
            photo.add_overlay(&b);
            b
        });
        let back = gtk::Button::builder()
            .child(&adw::ButtonContent::builder().icon_name("view-grid-symbolic").label(gettext("Grid")).build())
            .tooltip_text(gettext("Back to the grid (Esc)"))
            .build();
        let s = sender.clone();
        back.connect_clicked(move |_| s.input(act(Act::Preview(None))));
        let large_name = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::Middle).build();
        let pick = gtk::ToggleButton::builder().tooltip_text(gettext("Select this photo (Space)")).build();
        let bar = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .css_classes(["osd", "toolbar", "library-bar"])
            .build();
        bar.append(&back);
        bar.append(&large_name);
        let (row, stars) = star_row(sender, |n| Msg::Library(LibraryMsg::Rate(None, n, true)));
        bar.append(&row);
        bar.append(&pick);
        let shot = gtk::Label::builder()
            .css_classes(["caption", "library-shot"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let under = vbox(10);
        under.set_valign(gtk::Align::End);
        under.set_margin_start(16);
        under.set_margin_end(16);
        under.set_margin_bottom(16);
        under.append(&shot);
        under.append(&bar);
        photo.add_overlay(&under);

        let fade = gtk::StackTransitionType::Crossfade;
        let pages = gtk::Stack::builder().transition_type(fade).transition_duration(120).build();
        pages.add_named(&start, Some("start"));
        let loading = adw::Spinner::builder().width_request(48).height_request(48).halign(gtk::Align::Center).build();
        pages.add_named(&loading, Some("loading"));
        pages.add_named(&empty, Some("empty"));
        pages.add_named(&rubber_band(&scroll, &store, sender), Some("grid"));
        pages.add_named(&photo, Some("photo"));

        // ---------------- the bars
        let header = adw::HeaderBar::new();
        let open = gtk::Button::builder()
            .child(
                &adw::ButtonContent::builder().icon_name("folder-open-symbolic").label(gettext("Open Folder…")).build(),
            )
            .tooltip_text(gettext("Open another folder (Ctrl+O)"))
            .build();
        let s = sender.clone();
        open.connect_clicked(move |_| s.input(Msg::Library(LibraryMsg::Choose)));
        let leave = header_button(
            "go-previous-symbolic",
            &gettext("Back to the grid (Esc)"),
            || act(Act::Preview(None)),
            sender,
        );
        header.pack_start(&leave);
        header.pack_start(&open);
        let up = header_button("go-up-symbolic", &gettext("Folder above (Alt+Up)"), || act(Act::Up), sender);
        header.pack_start(&up);
        let crumbs = gtk::Box::builder().css_classes(["crumbs"]).build();
        header.set_title_widget(Some(&crumbs));
        let edit = gtk::Button::builder()
            .css_classes(["suggested-action"])
            .tooltip_text(gettext("Edit the selected photos (Ctrl+Enter)"))
            .build();
        let s = sender.clone();
        edit.connect_clicked(move |_| s.input(Msg::Library(LibraryMsg::Edit)));
        header.pack_end(&edit);

        let syncing = Rc::new(Cell::new(false));
        let send = {
            let (s, syncing) = (sender.clone(), syncing.clone());
            move |a: Act| {
                if !syncing.get() {
                    s.input(act(a));
                }
            }
        };
        let kind = dropdown(Kind::ALL.map(kind_name).to_vec(), &gettext("Show"));
        let snd = send.clone();
        kind.connect_selected_notify(move |d| snd(Act::Kind(Kind::ALL[d.selected() as usize % Kind::ALL.len()])));
        let sort = dropdown(Sort::ALL.map(sort_name).to_vec(), &gettext("Sort by"));
        let snd = send.clone();
        sort.connect_selected_notify(move |d| snd(Act::Sort(Sort::ALL[d.selected() as usize % Sort::ALL.len()])));
        let descending = gtk::ToggleButton::new();
        let snd = send.clone();
        descending.connect_toggled(move |b| snd(Act::Descending(b.is_active())));
        let pk = pick.clone();
        let (s, sync) = (sender.clone(), syncing.clone());
        pk.connect_toggled(move |_| {
            if !sync.get() {
                s.input(act(Act::ToggleShown));
            }
        });
        let count = gtk::Label::builder().css_classes(["dim-label"]).hexpand(true).xalign(1.0).build();
        let all = gtk::Button::builder()
            .label(gettext("Select all"))
            .tooltip_text(gettext("Select all the photos shown (Ctrl+A)"))
            .css_classes(["flat"])
            .build();
        let s = sender.clone();
        all.connect_clicked(move |_| s.input(act(Act::All)));
        let clear = gtk::Button::builder().label(gettext("Select none")).css_classes(["flat"]).build();
        let s = sender.clone();
        clear.connect_clicked(move |_| s.input(act(Act::Clear)));
        let tools = gtk::Box::builder().spacing(8).css_classes(["toolbar"]).build();
        for w in [kind.upcast_ref::<gtk::Widget>(), sort.upcast_ref(), descending.upcast_ref(), count.upcast_ref()] {
            tools.append(w);
        }
        tools.append(&all);
        tools.append(&clear);

        let root = adw::ToolbarView::new();
        root.add_top_bar(&header);
        root.add_top_bar(&tools);
        root.set_content(Some(&pages));

        // Before the widgets: arrows and Space would move the focus and press its button.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (s, p, g, model) = (sender.clone(), pages.clone(), grid.clone(), store.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let alt = mods.contains(gdk::ModifierType::ALT_MASK);
            let focused = || {
                g.root().and_then(|r| r.focus()).filter(|f| f.is_ancestor(&g))?;
                let cell = g.focus_child().and_then(|w| w.first_child())?;
                let at = |t: &Rc<Tile>| {
                    t.seat.borrow().as_ref().is_some_and(|s| *s.cell.upcast_ref::<gtk::Widget>() == cell)
                };
                let mut tiles = model.iter::<glib::BoxedAnyObject>().flatten().filter_map(|o| tile(o.upcast_ref()));
                tiles.find(at).map(|t| t.index)
            };
            let digit = key.to_unicode().and_then(|c| c.to_digit(6)).filter(|_| !ctrl && !alt);
            let one = p.visible_child_name().as_deref() == Some("photo");
            let msg = match key {
                gdk::Key::Return | gdk::Key::KP_Enter if ctrl => Msg::Library(LibraryMsg::Edit),
                gdk::Key::a if ctrl => act(Act::All),
                gdk::Key::o if ctrl => Msg::Library(LibraryMsg::Choose),
                gdk::Key::F5 => act(Act::Reload),
                gdk::Key::F11 => Msg::Fullscreen,
                gdk::Key::Up if alt => act(Act::Up),
                gdk::Key::Left if one => act(Act::Step(-1)),
                gdk::Key::Right if one => act(Act::Step(1)),
                gdk::Key::Escape | gdk::Key::BackSpace | gdk::Key::Return if one => act(Act::Preview(None)),
                gdk::Key::space if one => act(Act::ToggleShown),
                gdk::Key::space => match focused() {
                    Some(i) => act(Act::Toggle(i)),
                    None => return glib::Propagation::Proceed,
                },
                _ => {
                    let Some(n) = digit else { return glib::Propagation::Proceed };
                    let at = if one { None } else { focused() };
                    if !one && at.is_none() {
                        return glib::Propagation::Proceed;
                    }
                    Msg::Library(LibraryMsg::Rate(at, n as u8, false))
                }
            };
            s.input(msg);
            glib::Propagation::Stop
        });
        root.add_controller(keys);

        Self {
            root,
            pages,
            crumbs,
            up,
            open,
            leave,
            tools,
            kind,
            sort,
            descending,
            count,
            clear,
            edit,
            grid,
            store,
            empty,
            dir: None,
            tiles: Vec::new(),
            frames: HashMap::new(),
            large,
            fitted,
            framed,
            stars,
            large_name,
            shot,
            pick,
            step,
            syncing,
        }
    }

    /// Shows `l` as it is now.
    pub fn show(&mut self, l: &mut Library, sender: &ComponentSender<App>) {
        self.syncing.set(true);
        self.kind.set_selected(Kind::ALL.iter().position(|k| *k == l.order.kind).unwrap_or(0) as u32);
        self.sort.set_selected(Sort::ALL.iter().position(|s| *s == l.order.sort).unwrap_or(0) as u32);
        let desc = l.order.descending;
        self.descending.set_active(desc);
        self.descending.set_icon_name(if desc {
            "view-sort-descending-symbolic"
        } else {
            "view-sort-ascending-symbolic"
        });
        let tip = if desc { gettext("Descending") } else { gettext("Ascending") };
        self.descending.set_tooltip_text(Some(&tip));
        self.descending.update_property(&[gtk::accessible::Property::Label(&tip)]);
        self.fill(l, sender);
        let one = l.preview.and_then(|i| Some((i, l.photo(i)?)));
        if let Some((i, e)) = one {
            let frame = |big| self.frames.get(&(e.id.clone(), big));
            let shown = frame(true).or_else(|| frame(false));
            self.large.set_paintable(shown);
            if let Some(t) = shown {
                self.fitted.set_ratio(t.width() as f32 / t.height().max(1) as f32);
            }
            show_stars(&self.stars, e.rating);
            self.large_name.set_label(&format!("{}   {} / {}", e.name(), i + 1, l.len()));
            self.shot.set_label(l.shot(e));
            let picked = l.selected.contains(&e.path);
            set_class(&self.framed, "picked", picked && shown.is_some());
            set_class(&self.pick, "suggested-action", picked);
            self.pick.set_active(picked);
            let (icon, label) = if picked {
                ("object-select-symbolic", gettext("Selected"))
            } else {
                ("list-add-symbolic", gettext("Select"))
            };
            self.pick.set_child(Some(&adw::ButtonContent::builder().icon_name(icon).label(label).build()));
            self.step[0].set_sensitive(i > 0);
            self.step[1].set_sensitive(i + 1 < l.len());
        }
        self.syncing.set(false);

        let n = l.selected.len();
        self.count.set_label(&match n {
            0 => gettext!("{} photos", l.len()),
            n => gettext!("{} photos, {} selected", l.len(), n),
        });
        self.clear.set_visible(n > 0);
        let chosen = l.chosen().len();
        self.edit.set_label(&edit_label(chosen));
        self.edit.set_sensitive(chosen > 0);
        self.tools.set_visible(l.dir.is_some() && one.is_none());
        self.leave.set_visible(one.is_some());
        self.open.set_visible(one.is_none());
        self.up.set_visible(one.is_none());
        self.up.set_sensitive(l.dir.as_ref().is_some_and(|d| d.parent().is_some()));
        let nothing = self.tiles.is_empty();
        if let Some(e) = &l.error {
            self.empty.set_title(&gettext("Cannot read this folder"));
            self.empty.set_description(Some(&glib::markup_escape_text(e)));
        } else {
            self.empty.set_title(&gettext("No photos here"));
            self.empty.set_description(None);
        }
        let page = match () {
            _ if l.dir.is_none() => "start",
            _ if one.is_some() => "photo",
            _ if l.error.is_some() || (nothing && !l.loading) => "empty",
            _ if nothing => "loading",
            _ => "grid",
        };
        if self.pages.visible_child_name().as_deref() != Some(page) {
            self.pages.set_visible_child_name(page);
            if page == "photo" {
                self.large.grab_focus();
            }
        }
        if let Some(i) = l.reveal().filter(|_| page == "grid") {
            let at = (l.folders.len() + i) as u32;
            self.grid.scroll_to(at, gtk::ListScrollFlags::FOCUS, None);
        }
    }

    /// The grid's tiles, and the way down to its folder.
    fn fill(&mut self, l: &Library, sender: &ComponentSender<App>) {
        if self.dir != l.dir {
            self.dir.clone_from(&l.dir);
            while let Some(w) = self.crumbs.first_child() {
                self.crumbs.remove(&w);
            }
            let all = l.crumbs();
            // The last few: the header has no room for more.
            let first = all.len().saturating_sub(4);
            for (i, dir) in all.iter().enumerate().skip(first) {
                if i > first {
                    self.crumbs.append(&gtk::Label::builder().label("/").css_classes(["dim-label"]).build());
                }
                let label = gtk::Label::builder()
                    .label(name(dir))
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .max_width_chars(18)
                    .build();
                let b = gtk::Button::builder().child(&label).css_classes(["flat"]).build();
                b.set_tooltip_text(Some(&dir.to_string_lossy()));
                if i + 1 == all.len() {
                    b.add_css_class("heading");
                }
                let (s, dir) = (sender.clone(), dir.clone());
                b.connect_clicked(move |_| s.input(act(Act::Open(dir.clone()))));
                self.crumbs.append(&b);
            }
        }
        let folder = |d: &PathBuf| (What::Folder(d.clone()), name(d), 0);
        let photo = |(i, e): (usize, &Entry)| (What::Photo(e.id.clone()), e.name(), i);
        let want: Vec<_> = l.folders.iter().map(folder).chain(l.shown().enumerate().map(photo)).collect();
        if !self.tiles.iter().map(|t| &t.what).eq(want.iter().map(|w| &w.0)) {
            let tiles = want.into_iter().map(|(what, name, index)| {
                let frame = match &what {
                    What::Photo(id) => self.frames.get(&(id.clone(), false)).cloned(),
                    What::Folder(_) => None,
                };
                let frame = RefCell::new(frame);
                let (picked, rating) = Default::default();
                Rc::new(Tile { what, name, index, picked, rating, frame, seat: RefCell::new(None) })
            });
            self.tiles = tiles.collect();
            let objects: Vec<_> = self.tiles.iter().map(|t| glib::BoxedAnyObject::new(t.clone())).collect();
            self.store.splice(0, self.store.n_items(), &objects);
        }
        let photos = self.tiles.iter().skip(l.folders.len());
        for (t, (picked, e)) in photos.zip(l.picked().into_iter().zip(l.shown())) {
            let was = (t.picked.replace(picked), t.rating.replace(e.rating));
            if was != (picked, e.rating) {
                t.show();
            }
        }
    }

    /// `ask`'s thumbnail arrived.
    pub fn set_thumb(&mut self, ask: &Ask, thumb: Option<Thumb>) {
        let Some(t) = thumb else { return };
        let t: gdk::Texture = texture(t.width, t.height, display_color::to_monitor(t.rgba)).upcast();
        self.frames.insert((ask.id.clone(), ask.big), t);
        if !ask.big {
            self.set_tile(&ask.id);
        }
    }

    /// Lets go of a thumbnail long unseen.
    pub fn drop_thumb(&mut self, id: &str, big: bool) {
        self.frames.remove(&(id.to_owned(), big));
        if !big {
            self.set_tile(id);
        }
    }

    fn set_tile(&self, id: &str) {
        if let Some(t) = self.tiles.iter().find(|t| matches!(&t.what, What::Photo(i) if i == id)) {
            t.frame.replace(self.frames.get(&(id.to_owned(), false)).cloned());
            t.show();
        }
    }
}

fn tile(o: &glib::Object) -> Option<Rc<Tile>> {
    Some(o.downcast_ref::<glib::BoxedAnyObject>()?.borrow::<Rc<Tile>>().clone())
}

fn is_folder(o: &glib::BoxedAnyObject) -> bool {
    matches!(o.borrow::<Rc<Tile>>().what, What::Folder(_))
}

/// Makes the tiles as they come near the part in sight.
fn factory(sender: &ComponentSender<App>) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    let s = sender.clone();
    f.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(t) = item.item().as_ref().and_then(tile) else { return };
        item.set_child(Some(&cell(&t, &s)));
        t.show();
    });
    f.connect_unbind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if let Some(t) = item.item().as_ref().and_then(tile) {
            t.seat.take();
        }
        item.set_child(gtk::Widget::NONE);
    });
    f
}

fn cell(t: &Rc<Tile>, sender: &ComponentSender<App>) -> gtk::Overlay {
    let body = vbox(4);
    let pic = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
    pic.set_size_request(208, 148);
    let caption = gtk::Label::builder()
        .label(&t.name)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(20)
        .css_classes(["caption"])
        .build();
    let button =
        gtk::Button::builder().child(&body).css_classes(["flat", "library-tile"]).tooltip_text(&t.name).build();
    // The grid's own focus, which its arrow keys move.
    button.set_focusable(false);
    button.update_property(&[gtk::accessible::Property::Label(&t.name)]);
    let root = gtk::Overlay::builder().child(&button).css_classes(["library-cell"]).build();
    let s = sender.clone();
    match &t.what {
        What::Folder(dir) => {
            let icon = gtk::Image::builder().icon_name("folder").pixel_size(96).build();
            icon.set_size_request(208, 148);
            body.append(&icon);
            body.append(&caption);
            let dir = dir.clone();
            button.connect_clicked(move |_| s.input(act(Act::Open(dir.clone()))));
            return root;
        }
        What::Photo(_) => {
            body.append(&pic);
            body.append(&caption);
            // Room for the stars, which lie over the button.
            body.append(&gtk::Box::builder().height_request(22).build());
        }
    }
    let index = t.index;
    let check = check(sender, Act::Toggle(index));
    // The grid's own focus, as above.
    check.set_focusable(false);
    root.add_overlay(&check);
    // One label, not five buttons: a grid has hundreds of tiles.
    let stars = gtk::Label::builder()
        .css_classes(["library-stars"])
        .halign(gtk::Align::Center)
        .valign(gtk::Align::End)
        .tooltip_text(gettext("Stars"))
        .build();
    let click = gtk::GestureClick::new();
    let snd = sender.clone();
    click.connect_released(move |g, _, x, _| {
        let width = g.widget().map_or(0, |w| w.width()).max(1) as f64;
        let n = ((x / width * 5.0).floor().clamp(0.0, 4.0) as u8) + 1;
        snd.input(Msg::Library(LibraryMsg::Rate(Some(index), n, true)));
    });
    stars.add_controller(click);
    root.add_overlay(&stars);
    // A click shows the photo large; with Ctrl it picks it, with Shift all up to it.
    let held = Rc::new(Cell::new(gdk::ModifierType::empty()));
    let click = gtk::GestureClick::new();
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let mods = held.clone();
    click.connect_pressed(move |g, _, _, _| mods.set(g.current_event_state()));
    button.add_controller(click);
    button.connect_clicked(move |b| {
        focus_tile(b);
        let mods = held.replace(gdk::ModifierType::empty());
        s.input(act(if mods.contains(gdk::ModifierType::SHIFT_MASK) {
            Act::Range(index)
        } else if mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::META_MASK) {
            Act::Toggle(index)
        } else {
            Act::Preview(Some(index))
        }));
    });
    // Rested on, its large copy is read ahead of the click.
    let motion = gtk::EventControllerMotion::new();
    let snd = sender.clone();
    motion.connect_enter(move |m, _, _| {
        let (m, snd) = (m.downgrade(), snd.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
            if m.upgrade().is_some_and(|m| m.contains_pointer()) {
                snd.input(act(Act::Hover(index)));
            }
        });
    });
    root.add_controller(motion);
    t.seat.replace(Some(Seat { cell: root.clone(), pic, stars }));
    root
}

/// The photo clicked is the one the keys act on.
fn focus_tile(w: &gtk::Button) {
    if let Some(item) = w.ancestor(gtk::Overlay::static_type()).and_then(|cell| cell.parent()) {
        item.grab_focus();
    }
}

/// The circle in a photo's corner that picks it: a tick once it is.
fn check(sender: &ComponentSender<App>, a: Act) -> gtk::Button {
    let b = header_button(
        "object-select-symbolic",
        &gettext("Select or unselect the photo"),
        move || act(a.clone()),
        sender,
    );
    b.set_css_classes(&["library-check"]);
    b.set_halign(gtk::Align::End);
    b.set_valign(gtk::Align::Start);
    b.connect_clicked(focus_tile);
    b
}

/// Dragging over the grid picks the photos in the rectangle, scrolling at its edges.
fn rubber_band(scroll: &gtk::ScrolledWindow, store: &gio::ListStore, sender: &ComponentSender<App>) -> gtk::Overlay {
    #[derive(Clone, Copy, Default)]
    struct Band {
        /// Where it starts, in the content; where the pointer is, in sight.
        from: [f64; 2],
        to: [f64; 2],
        on: bool,
    }
    let band = Rc::new(Cell::new(Band::default()));
    let area = gtk::Fixed::builder().can_target(false).overflow(gtk::Overflow::Hidden).build();
    let frame = gtk::Box::builder().css_classes(["rubberband"]).visible(false).build();
    area.put(&frame, 0.0, 0.0);
    let over = gtk::Overlay::builder().child(scroll).build();
    over.add_overlay(&area);

    let last = Rc::new(RefCell::new(Vec::new()));
    let apply = {
        let (band, frame, area, scroll) = (band.clone(), frame.clone(), area.clone(), scroll.clone());
        let (store, s, last) = (store.clone(), sender.clone(), last.clone());
        move || {
            let b = band.get();
            let y0 = b.from[1] - scroll.vadjustment().value();
            let (x, y) = (b.from[0].min(b.to[0]), y0.min(b.to[1]));
            let (w, h) = ((b.from[0] - b.to[0]).abs(), (y0 - b.to[1]).abs());
            // Fixed takes the place of its child out of sight too, but not its size: that is clipped here.
            let top = y.max(-4.0);
            area.move_(&frame, x, top);
            frame.set_size_request(w as i32, ((y + h).min(scroll.height() as f64 + 4.0) - top).max(0.0) as i32);
            frame.set_visible(true);
            let rect = gtk::graphene::Rect::new(x as f32, y as f32, w.max(1.0) as f32, h.max(1.0) as f32);
            let mut inside = Vec::new();
            for t in store.iter::<glib::BoxedAnyObject>().flatten().filter_map(|o| tile(o.upcast_ref())) {
                let seat = t.seat.borrow();
                // Without widgets it is far out of sight: in the rectangle if it was when it had some.
                let hit = match &*seat {
                    Some(s) => s.cell.compute_bounds(&scroll).is_some_and(|r| r.intersection(&rect).is_some()),
                    None => last.borrow().binary_search(&t.index).is_ok() && matches!(t.what, What::Photo(_)),
                };
                if hit {
                    inside.push(t.index);
                }
            }
            if *last.borrow() != inside {
                last.replace(inside.clone());
                s.input(act(Act::Band(Some(inside))));
            }
        }
    };
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (b, sc) = (band.clone(), scroll.clone());
    drag.connect_drag_begin(move |g, x, y| {
        // A finger scrolls; the scrollbar is dragged itself.
        let touch = g.device().is_some_and(|d| d.source() == gdk::InputSource::Touchscreen);
        let bar = sc.pick(x, y, gtk::PickFlags::DEFAULT);
        if touch || bar.is_some_and(|w| w.ancestor(gtk::Scrollbar::static_type()).is_some()) {
            g.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        b.set(Band { from: [x, y + sc.vadjustment().value()], to: [x, y], on: false });
    });
    let (b, sc, l) = (band.clone(), scroll.clone(), last.clone());
    let update = apply.clone();
    drag.connect_drag_update(move |g, dx, dy| {
        let Some((x, y)) = g.start_point() else { return };
        let now = b.get();
        if !now.on {
            if dx.hypot(dy) < 8.0 {
                return;
            }
            // From here on the press is no click on the photo under it.
            g.set_state(gtk::EventSequenceState::Claimed);
            l.borrow_mut().clear();
            let (b, update) = (b.clone(), update.clone());
            sc.add_tick_callback(move |sc, _| {
                let Band { to: [_, y], on, .. } = b.get();
                if !on {
                    return glib::ControlFlow::Break;
                }
                // At an edge, the faster the further.
                let (edge, h) = (40.0, sc.height() as f64);
                let by = (y - (h - edge)).clamp(0.0, 2.0 * edge) - (edge - y).clamp(0.0, 2.0 * edge);
                if by != 0.0 {
                    let adj = sc.vadjustment();
                    let was = adj.value();
                    adj.set_value(was + by * 0.4);
                    if adj.value() != was {
                        update();
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        b.set(Band { to: [x + dx, y + dy], on: true, ..now });
        update();
    });
    let s = sender.clone();
    let end = move || {
        let now = band.get();
        if now.on {
            band.set(Band { on: false, ..now });
            frame.set_visible(false);
            s.input(act(Act::Band(None)));
        }
    };
    let e = end.clone();
    drag.connect_drag_end(move |_, _, _| e());
    drag.connect_cancel(move |_, _| end());
    scroll.add_controller(drag);
    over
}
