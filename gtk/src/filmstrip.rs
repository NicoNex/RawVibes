//! Filmstrip under the Grade canvas: the photos graded together, each shown
//! through the current grade, and a grid view of all of them, so a look can
//! be judged on skin, sky, foliage and night shots at once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crate::gettext;
use rawvibes_core::sidecar::Label;
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib};
use relm4::{ComponentSender, gtk};

use crate::{App, Msg, header_button, vbox};

/// Longest side of strip photos, kept decoded so a profile change only re-encodes them.
pub const ROLL_PX: u32 = 720;

/// A photo of the strip.
struct Card {
    id: u64,
    name: String,
    /// Its place in the roll.
    index: Cell<usize>,
    frame: RefCell<Option<gdk::Texture>>,
    marks: Cell<(u8, Label)>,
    active: Cell<bool>,
    /// Its widgets in the strip and in the grid, where it is near enough to the part in sight to have any.
    seats: [RefCell<Option<Seat>>; 2],
}

struct Seat {
    button: gtk::Button,
    pic: gtk::Picture,
    mark: gtk::Label,
}

impl Card {
    fn show(&self) {
        let (rating, label) = self.marks.get();
        for seat in &self.seats {
            let seat = seat.borrow();
            let Some(Seat { button, pic, mark }) = &*seat else { continue };
            pic.set_paintable(self.frame.borrow().as_ref());
            // A label alone shows as a dot in its colour.
            mark.set_label(&if rating == 0 { "●".to_string() } else { stars(rating) });
            set_label_class(mark, label);
            mark.set_visible(rating > 0 || label != Label::None);
            if self.active.get() { button.add_css_class("active") } else { button.remove_css_class("active") }
        }
    }
}

pub struct Filmstrip {
    /// Revealed once a photo is open.
    pub root: gtk::Revealer,
    /// The grid view, shown in place of the single photo.
    pub grid_root: gtk::ScrolledWindow,
    list: gtk::ListView,
    grid: gtk::GridView,
    /// Shows only the photos with at least some stars, or with a colour label.
    filter: gtk::DropDown,
    cards: Vec<(Rc<Card>, glib::BoxedAnyObject)>,
    /// The cards the filter lets through.
    shown: gio::ListStore,
}

/// Stars as text: "★★★☆☆", empty when unrated.
pub fn stars(rating: u8) -> String {
    if rating == 0 { String::new() } else { (1..=5).map(|i| if i <= rating { '★' } else { '☆' }).collect() }
}

/// CSS class of a label: its colour (see the app CSS).
pub fn label_class(l: Label) -> &'static str {
    match l {
        Label::None => "label-none",
        Label::Red => "label-red",
        Label::Yellow => "label-yellow",
        Label::Green => "label-green",
        Label::Blue => "label-blue",
        Label::Purple => "label-purple",
    }
}

/// Gives `w` the class of label `l`, and drops the others.
pub fn set_label_class(w: &impl IsA<gtk::Widget>, l: Label) {
    Label::ALL.into_iter().for_each(|x| w.remove_css_class(label_class(x)));
    w.add_css_class(label_class(l));
}

pub fn label_name(l: Label) -> String {
    match l {
        Label::None => gettext("No label"),
        Label::Red => gettext("Red"),
        Label::Yellow => gettext("Yellow"),
        Label::Green => gettext("Green"),
        Label::Blue => gettext("Blue"),
        Label::Purple => gettext("Purple"),
    }
}

/// Filter row `f` of the dropdown: 0 all, 1–5 at least that many stars, then the colour labels.
fn shown(f: u32, rating: u8, label: Label) -> bool {
    match f {
        0 => true,
        1..=5 => rating as u32 >= f,
        _ => Label::ALL.get(f as usize - 5) == Some(&label),
    }
}

impl Filmstrip {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let add = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(gettext("Add photos to grade together"))
            .valign(gtk::Align::Center)
            .css_classes(["circular", "roll-add"])
            .margin_start(6)
            .margin_end(6)
            .build();
        add.update_property(&[gtk::accessible::Property::Label(&gettext("Add photos"))]);
        let s = sender.clone();
        add.connect_clicked(move |_| s.input(Msg::Open));
        let mut items = vec![gettext("All photos")];
        items.extend((1..=5).map(|n| if n == 5 { stars(5) } else { format!("{} +", stars(n).trim_end_matches('☆')) }));
        items.extend(Label::ALL[1..].iter().map(|&l| label_name(l)));
        let items: Vec<&str> = items.iter().map(String::as_str).collect();
        let filter = gtk::DropDown::builder()
            .model(&gtk::StringList::new(&items))
            .tooltip_text(gettext("Show only some photos: by stars or colour label"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        filter.update_property(&[gtk::accessible::Property::Label(&gettext("Filter photos"))]);
        let s = sender.clone();
        filter.connect_selected_notify(move |_| s.input(Msg::RollFilter));
        let shown = gio::ListStore::new::<glib::BoxedAnyObject>();
        let list = gtk::ListView::builder()
            .orientation(gtk::Orientation::Horizontal)
            .model(&gtk::NoSelection::new(Some(shown.clone())))
            .factory(&factory(0, sender))
            .build();
        list.update_property(&[gtk::accessible::Property::Label(&gettext("Photos"))]);
        let scroll = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .propagate_natural_width(true)
            .child(&list)
            .build();
        // A mouse wheel scrolls it too.
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        let adj = scroll.hadjustment();
        wheel.connect_scroll(move |c, _, dy| {
            let step = if c.unit() == gdk::ScrollUnit::Wheel { adj.page_size().powf(2.0 / 3.0) } else { 1.0 };
            adj.set_value(adj.value() + dy * step);
            if dy == 0.0 { glib::Propagation::Proceed } else { glib::Propagation::Stop }
        });
        scroll.add_controller(wheel);
        let strip = gtk::Box::builder().spacing(4).css_classes(["filmstrip"]).build();
        strip.append(&scroll);
        strip.append(&add);
        strip.append(&filter);
        let root = gtk::Revealer::builder()
            .child(&strip)
            .reveal_child(false)
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .build();

        let grid = gtk::GridView::builder()
            .model(&gtk::NoSelection::new(Some(shown.clone())))
            .factory(&factory(1, sender))
            // Pictures shrink to their cell, so the columns come from these bounds.
            .min_columns(2)
            .max_columns(3)
            .build();
        let grid_root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&grid)
            .css_classes(["canvas", "roll-grid"])
            .build();

        // What is in sight, for only that to be read.
        let views = [(scroll.clone(), scroll.hadjustment()), (grid_root.clone(), grid_root.vadjustment())];
        let (v, model, s, last) = (views.clone(), shown.clone(), sender.clone(), RefCell::new(Vec::new()));
        let report = Rc::new(move || {
            let mut ids: Vec<u64> = Vec::new();
            for (_, adj) in v.iter().filter(|(w, adj)| w.is_mapped() && adj.upper() > 0.0) {
                let at = |x: f64| x / adj.upper() * model.n_items() as f64;
                // A card more on either side, a row's worth.
                let (from, to) = (at(adj.value()) - 3.0, at(adj.value() + adj.page_size()) + 3.0);
                let cards = (from.max(0.0) as u32..to.ceil() as u32).filter_map(|i| card(model.item(i)));
                ids.extend(cards.map(|c| c.id));
            }
            if last.replace(ids.clone()) != ids {
                s.input(Msg::RollSeen(ids));
            }
        });
        for (w, adj) in views {
            let r = report.clone();
            adj.connect_changed(move |_| r());
            let r = report.clone();
            adj.connect_value_changed(move |_| r());
            let r = report.clone();
            w.connect_map(move |_| r());
            let r = report.clone();
            w.connect_unmap(move |_| r());
        }
        shown.connect_items_changed(move |_, _, _, _| report());
        Self { root, grid_root, list, grid, filter, cards: Vec::new(), shown }
    }

    /// The cards of these photos, by id and name (some were added or removed); `set_marks` shows them.
    pub fn rebuild(&mut self, photos: Vec<(u64, String)>) {
        let mut old: HashMap<u64, _> = self.cards.drain(..).map(|c| (c.0.id, c)).collect();
        self.root.set_reveal_child(!photos.is_empty());
        let cards = photos.into_iter().enumerate().map(|(i, (id, name))| {
            let c = old.remove(&id).unwrap_or_else(|| {
                let c = Rc::new(Card {
                    id,
                    name,
                    index: Cell::new(i),
                    frame: Default::default(),
                    marks: Cell::new((0, Label::None)),
                    active: Cell::new(false),
                    seats: Default::default(),
                });
                (c.clone(), glib::BoxedAnyObject::new(c))
            });
            c.0.index.set(i);
            c
        });
        self.cards = cards.collect();
    }

    /// Marks the photo being edited, and brings it in sight.
    pub fn set_active(&self, active: Option<usize>) {
        for (i, (c, _)) in self.cards.iter().enumerate() {
            if c.active.replace(Some(i) == active) != (Some(i) == active) {
                c.show();
            }
        }
        let at = active.and_then(|i| self.shown.find(&self.cards.get(i)?.1));
        if let Some(at) = at {
            self.list.scroll_to(at, gtk::ListScrollFlags::NONE, None);
            if self.grid.is_mapped() {
                self.grid.scroll_to(at, gtk::ListScrollFlags::NONE, None);
            }
        }
    }

    /// Whether the filter lets a photo with these marks through.
    pub fn shows(&self, rating: u8, label: Label) -> bool {
        shown(self.filter.selected(), rating, label)
    }

    /// Each photo's stars and label, and only those the filter lets through.
    pub fn set_marks(&self, marks: &[(u8, Label)]) {
        let f = self.filter.selected();
        let mut visible = Vec::new();
        for ((c, object), &(rating, label)) in self.cards.iter().zip(marks) {
            if c.marks.replace((rating, label)) != (rating, label) {
                c.show();
            }
            if shown(f, rating, label) {
                visible.push(object.clone());
            }
        }
        // Only what changed, so the strip stays scrolled where it is.
        let old: Vec<_> = self.shown.iter::<glib::BoxedAnyObject>().flatten().collect();
        let (from, left, put) = changed(&old, &visible);
        if left > 0 || !put.is_empty() {
            self.shown.splice(from as u32, left as u32, put);
        }
    }

    /// The graded rendition of photo `id`.
    pub fn set_frame(&self, id: u64, texture: gdk::MemoryTexture) {
        if let Some((c, _)) = self.cards.iter().find(|c| c.0.id == id) {
            c.frame.replace(Some(texture.upcast()));
            c.show();
        }
    }

    /// Photo `id` is out of sight: a small frame holds its place.
    pub fn shrink(&self, id: u64) {
        let Some((c, _)) = self.cards.iter().find(|c| c.0.id == id) else { return };
        let small = c.frame.borrow().as_ref().and_then(third);
        if small.is_some() {
            c.frame.replace(small);
            c.show();
        }
    }
}

/// Where `new` differs from `old`: from which item, how many of `old`'s go, and what replaces them.
fn changed<'a, T: PartialEq>(old: &[T], new: &'a [T]) -> (usize, usize, &'a [T]) {
    let from = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[from..].iter().rev().zip(new[from..].iter().rev()).take_while(|(a, b)| a == b).count();
    (from, old.len() - from - end, &new[from..new.len() - end])
}

/// `t` at a third of its size.
fn third(t: &gdk::Texture) -> Option<gdk::Texture> {
    let (w, h) = (t.width() as usize, t.height() as usize);
    let (sw, sh) = (w / 3, h / 3);
    if sw == 0 || sh == 0 {
        return None;
    }
    let mut px = vec![0u8; w * h * 4];
    t.download(&mut px, w * 4);
    let mut out = Vec::with_capacity(sw * sh * 4);
    for y in 0..sh {
        for x in 0..sw {
            for k in 0..4 {
                let sum: u32 = (0..9).map(|n| px[((3 * y + n / 3) * w + 3 * x + n % 3) * 4 + k] as u32).sum();
                out.push((sum / 9) as u8);
            }
        }
    }
    let bytes = glib::Bytes::from_owned(out);
    // What `download` writes.
    let format = if cfg!(target_endian = "little") {
        gdk::MemoryFormat::B8g8r8a8Premultiplied
    } else {
        gdk::MemoryFormat::A8r8g8b8Premultiplied
    };
    Some(gdk::MemoryTexture::new(sw as i32, sh as i32, format, &bytes, sw * 4).upcast())
}

fn card(item: Option<glib::Object>) -> Option<Rc<Card>> {
    Some(item?.downcast_ref::<glib::BoxedAnyObject>()?.borrow::<Rc<Card>>().clone())
}

/// Makes the strip's cards (`seat` 0) or the grid's cells (1) as they come near the part in sight.
fn factory(seat: usize, sender: &ComponentSender<App>) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    let s = sender.clone();
    f.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(c) = card(item.item()) else { return };
        // The button inside takes the clicks and the focus.
        item.set_activatable(false);
        item.set_focusable(false);
        let (root, widgets) = if seat == 0 { strip_card(&c, &s) } else { grid_card(&c, &s) };
        item.set_child(Some(&root));
        c.seats[seat].replace(Some(widgets));
        c.show();
    });
    f.connect_unbind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if let Some(c) = card(item.item()) {
            c.seats[seat].take();
        }
        item.set_child(gtk::Widget::NONE);
    });
    f
}

fn strip_card(c: &Rc<Card>, sender: &ComponentSender<App>) -> (gtk::Widget, Seat) {
    let name = &c.name;
    let pic = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).width_request(132).height_request(88).build();
    let label = gtk::Label::builder()
        .label(name)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(16)
        .css_classes(["caption"])
        .build();
    let mark = mark_label();
    let body = vbox(4);
    body.append(&pic);
    body.append(&label);
    body.append(&mark);
    let button = gtk::Button::builder().child(&body).css_classes(["flat", "roll-card"]).tooltip_text(name).build();
    button.update_property(&[gtk::accessible::Property::Label(name)]);
    let (s, at) = (sender.clone(), c.clone());
    button.connect_clicked(move |_| s.input(Msg::RollSelect(at.index.get())));
    // The remove button sits beside the card button, never inside it.
    let remove = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text(gettext("Remove from the filmstrip"))
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(4)
        .margin_end(4)
        .css_classes(["circular", "osd", "roll-remove"])
        .build();
    remove.update_property(&[gtk::accessible::Property::Label(&gettext!("Remove {}", name))]);
    let (s, at) = (sender.clone(), c.clone());
    remove.connect_clicked(move |_| s.input(Msg::RollRemove(at.index.get())));
    let card = gtk::Overlay::builder().child(&button).css_classes(["roll-item"]).valign(gtk::Align::Start).build();
    card.add_overlay(&remove);
    (card.upcast(), Seat { button, pic, mark })
}

fn grid_card(c: &Rc<Card>, sender: &ComponentSender<App>) -> (gtk::Widget, Seat) {
    let pic = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Contain)
        .height_request(240)
        .hexpand(true)
        .can_shrink(true)
        .build();
    let caption = gtk::Label::builder()
        .label(&c.name)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .css_classes(["caption", "dim-label"])
        .build();
    let mark = mark_label();
    let cell = vbox(6);
    cell.append(&pic);
    cell.append(&caption);
    cell.append(&mark);
    let button = gtk::Button::builder()
        .child(&cell)
        .css_classes(["flat", "grid-card"])
        .tooltip_text(gettext("Edit this photo"))
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&c.name)]);
    let (s, at) = (sender.clone(), c.clone());
    button.connect_clicked(move |_| {
        s.input(Msg::RollSelect(at.index.get()));
        s.input(Msg::Grid(false));
    });
    (button.clone().upcast(), Seat { button, pic, mark })
}

/// Stars line of a card; its colour label is a dot drawn by CSS.
fn mark_label() -> gtk::Label {
    gtk::Label::builder().css_classes(["caption", "roll-mark"]).visible(false).build()
}

/// Five stars to click, each sending `msg` with its number; [`show_stars`] lights them.
pub fn star_row(
    sender: &ComponentSender<App>,
    msg: impl Fn(u8) -> Msg + Clone + 'static,
) -> (gtk::Box, Vec<gtk::Button>) {
    let row = gtk::Box::default();
    let stars = (1..=5u8).map(|n| {
        let msg = msg.clone();
        let b = header_button("non-starred-symbolic", &gettext!("{} stars ({})", n, n), move || msg(n), sender);
        b.add_css_class("flat");
        b.add_css_class("star");
        row.append(&b);
        b
    });
    let stars = stars.collect();
    (row, stars)
}

pub fn show_stars(stars: &[gtk::Button], rating: u8) {
    for (i, b) in stars.iter().enumerate() {
        let icon = if i < rating as usize { "starred-symbolic" } else { "non-starred-symbolic" };
        if b.icon_name().as_deref() != Some(icon) {
            b.set_icon_name(icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_replaced() {
        assert_eq!(changed(&[1, 2, 3], &[1, 2, 3]), (3, 0, &[][..]));
        assert_eq!(changed(&[1, 2, 3], &[1, 3]), (1, 1, &[][..]));
        assert_eq!(changed(&[1, 2], &[1, 2, 3, 4]), (2, 0, &[3, 4][..]));
        assert_eq!(changed(&[1, 1], &[1]), (1, 1, &[][..]));
        assert_eq!(changed(&[], &[7]), (0, 0, &[7][..]));
    }

    #[test]
    fn filter_rows() {
        assert!(shown(0, 0, Label::None));
        assert!(shown(3, 4, Label::None) && !shown(3, 2, Label::Red));
        assert!(shown(6, 0, Label::Red) && !shown(6, 5, Label::Green));
        assert!(shown(10, 0, Label::Purple));
        assert_eq!(stars(0), "");
        assert_eq!(stars(2), "★★☆☆☆");
    }
}
