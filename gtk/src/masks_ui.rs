//! The Masks tab: the photo's masks, their shapes and adjustments, and the tools on the canvas.
//! The pointer works on `Canvas` at once (whether a press is ours or pans the view cannot wait for a
//! message); the app takes the masks back with `MaskMsg::Pointer`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use rawvibes_core::gpu::{AiMasks, Deblur};
use rawvibes_core::masks::{
    BrushField, Concept, DetailField, Edit, Editor, Kind, Mask, Mode, PartField, Shape, TINTS, Target, View, color_at,
};
use rawvibes_core::photo::Photo;
use rawvibes_core::profiles::Profile;
use rawvibes_core::view::Region;
use relm4::gtk::prelude::*;
use relm4::gtk::{cairo, gdk, glib};
use relm4::{ComponentSender, adw, gtk};

use crate::widgets::Slider;
use crate::{App, CANVAS_MARGIN, Msg, gettext, section_with, vbox};

#[derive(Clone, Debug)]
pub enum MaskMsg {
    /// The tab came up or went away.
    Tab(bool),
    /// The pointer changed the masks on the canvas; `true` also when they are others, or a drag ended.
    Pointer(bool),
    Edit(Edit),
    /// Download a network, or stop.
    Model(bool),
}

/// What the pointer works on.
#[derive(Default)]
pub struct Canvas {
    pub editor: Editor,
    /// The grade's masks, as last taken by the app.
    pub masks: Vec<Mask>,
    pub view: Option<View>,
    /// The photo before the grade, what it shows and its encoding: where colours are picked.
    pub source: Option<(Arc<Photo>, Region, Profile)>,
}

impl Canvas {
    fn color(&self, p: [f32; 2]) -> Option<[f32; 3]> {
        let ((photo, region, profile), view) = (self.source.as_ref()?, self.view?);
        color_at(photo, region, *profile, view.long, p)
    }
}

/// Grab distance of the handles, in logical pixels.
const GRAB: f64 = 12.0;

/// What an AI mask finds.
pub fn concept_name(c: Concept) -> String {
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
                "This mask needs the {} network: {} MB to download once, free under the <a href=\"{}\">{}</a>. Photos stay on this computer.",
                m.name(),
                m.megabytes(),
                at,
                licence
            )
        }
        AiMasks::Downloading(m, _) => gettext!("Downloading {}…", m.name()),
        AiMasks::Looking(c) => gettext!("Looking for: {}…", concept_names(c)),
        AiMasks::NotFound(c) => gettext!("Not found in this photo: {}", concept_names(c)),
        AiMasks::Failed(e) => gettext!("AI masks unavailable: {}", glib::markup_escape_text(e)),
        AiMasks::Ready => return None,
    })
}

/// What the deblurring is up to, if it needs saying.
fn deblur_text(s: &Deblur) -> Option<String> {
    Some(match s {
        Deblur::Missing(m, why) if why.is_empty() => {
            let (licence, at) = m.licence();
            gettext!(
                "Deblurring needs the {} network: {} MB to download once, free under the <a href=\"{}\">{}</a>. Photos stay on this computer.",
                m.name(),
                m.megabytes(),
                at,
                licence
            )
        }
        Deblur::Missing(m, why) => gettext!("{} could not be downloaded: {}", m.name(), glib::markup_escape_text(why)),
        Deblur::Downloading(m, _) => gettext!("Downloading {}…", m.name()),
        Deblur::Running(_) => gettext("Deblurring… You can go on editing."),
        Deblur::Failed(e) => gettext!("Deblurring unavailable: {}", glib::markup_escape_text(e)),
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

fn kind_icon(k: Kind) -> String {
    format!("{}-symbolic", k.icon())
}

fn mode_name(m: Mode) -> String {
    match m {
        Mode::Add => gettext("Add"),
        Mode::Subtract => gettext("Subtract"),
        Mode::Intersect => gettext("Intersect"),
    }
}

fn mode_icon(m: Mode) -> String {
    format!("{}-symbolic", m.icon())
}

/// Mask `i`'s name, its shape's if it has none of its own.
pub fn name(masks: &[Mask], i: usize) -> String {
    let f = &masks[i];
    if f.name.is_empty() { format!("{} {}", kind_name(f.parts[0].shape.kind()), i + 1) } else { f.name.clone() }
}

fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .build();
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

fn icon_toggle(icon: &str, tip: &str, active: bool) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .active(active)
        .css_classes(["flat", "circular"])
        .valign(gtk::Align::Center)
        .build();
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

/// Marks what AI finds.
pub fn ai_badge() -> gtk::Label {
    gtk::Label::builder().label(gettext("AI")).css_classes(["ai-badge"]).valign(gtk::Align::Center).build()
}

/// What AI is up to: a network to download, the download, the work on the photo.
pub struct AiStatus {
    pub root: gtk::Box,
    text: gtk::Label,
    bar: gtk::ProgressBar,
    get: gtk::Button,
    stop: gtk::Button,
}

impl AiStatus {
    /// `msg`: to start (`true`) or stop its download.
    fn new(sender: &ComponentSender<App>, msg: fn(bool) -> Msg) -> Self {
        let text = gtk::Label::builder().wrap(true).xalign(0.0).use_markup(true).css_classes(["caption"]).build();
        let bar = gtk::ProgressBar::builder().build();
        bar.update_property(&[gtk::accessible::Property::Label(&gettext("Progress"))]);
        let get = gtk::Button::builder().label(gettext("Download")).css_classes(["suggested-action"]).build();
        let stop = gtk::Button::builder().label(gettext("Cancel")).build();
        let root = vbox(8);
        root.add_css_class("mask-ai");
        root.set_visible(false);
        root.append(&text);
        root.append(&bar);
        root.append(&get);
        root.append(&stop);
        for (b, on) in [(&get, true), (&stop, false)] {
            let snd = sender.clone();
            b.connect_clicked(move |_| snd.input(msg(on)));
        }
        Self { root, text, bar, get, stop }
    }

    fn show(&self, text: Option<String>, fraction: Option<f32>, missing: bool, downloading: bool) {
        self.root.set_visible(text.is_some());
        self.text.set_markup(&text.unwrap_or_default());
        self.bar.set_visible(fraction.is_some());
        self.bar.set_fraction(fraction.unwrap_or_default() as f64);
        self.get.set_visible(missing);
        self.stop.set_visible(downloading);
    }
}

/// A list row's content: a shape's icon and a name, with room for buttons after them.
fn row_box(kind: Kind, label: &str) -> gtk::Box {
    let b = gtk::Box::builder().spacing(8).css_classes(["mask-row"]).build();
    b.append(&gtk::Image::from_icon_name(&kind_icon(kind)));
    let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build();
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    b.append(&l);
    if kind.is_ai() {
        b.append(&ai_badge());
    }
    b
}

/// A menu of shapes to make for `target`.
fn kinds_menu(kinds: &[Kind], target: Target, send: &(impl Fn(Edit) + Clone + 'static)) -> gtk::Popover {
    let menu = vbox(0);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&menu)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .propagate_natural_width(true)
        .max_content_height(420)
        .build();
    let pop = gtk::Popover::builder().child(&scroll).css_classes(["menu"]).build();
    for &k in kinds {
        let b = gtk::Button::builder().child(&row_box(k, &kind_name(k))).css_classes(["flat"]).build();
        let (send, pop) = (send.clone(), pop.downgrade());
        b.connect_clicked(move |_| {
            if let Some(p) = pop.upgrade() {
                p.popdown();
            }
            send(Edit::Arm(k, target));
        });
        menu.append(&b);
    }
    pop
}

pub struct MasksUi {
    /// The tab's panel, and the layer of the canvas its tools work on.
    pub root: gtk::Box,
    pub overlay: gtk::DrawingArea,
    pub canvas: Rc<RefCell<Canvas>>,
    pub show: gtk::ToggleButton,
    tints: Vec<gtk::ToggleButton>,
    tools: Vec<(Kind, gtk::ToggleButton)>,
    hint: gtk::Label,
    /// What the AI masks are up to, and how it shows.
    pub ai: RefCell<Option<AiMasks>>,
    pub deblur: RefCell<Deblur>,
    ai_box: AiStatus,
    /// The same of the deblurring: here, and for the Photo tab.
    deblur_here: AiStatus,
    pub deblur_box: AiStatus,
    list: gtk::ListBox,
    /// The sections of the selected mask.
    selected: gtk::Box,
    pub name: gtk::EditableLabel,
    parts: gtk::ListBox,
    fields: Vec<(PartField, Slider)>,
    brush_box: gtk::Box,
    brush: Vec<(BrushField, Slider)>,
    erase: adw::ToggleGroup,
    pub follow: gtk::Switch,
    pick: gtk::ToggleButton,
    amount: Slider,
    details: Vec<(DetailField, Slider)>,
    /// The detail section, for RAWs.
    pub detail: gtk::Box,
    grain: Slider,
    /// Where the grading tools go while this tab shows.
    pub grading: gtk::Box,
    /// The controls are being set from the state: their echoes are not edits.
    syncing: Rc<Cell<bool>>,
    sender: ComponentSender<App>,
    /// What the two lists show: rebuilt only when it changes, not on a slider's every step.
    listed: RefCell<[String; 2]>,
}

/// The selected mask's name, to type over.
pub fn rename(name: &gtk::EditableLabel) {
    name.grab_focus();
    name.start_editing();
    name.select_region(0, -1);
}

impl MasksUi {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let canvas = Rc::new(RefCell::new(Canvas::default()));
        let syncing = Rc::new(Cell::new(false));
        // Sends a control's message unless it is only being set.
        let send = {
            let (s, syncing) = (sender.clone(), syncing.clone());
            move |m: Edit| {
                if !syncing.get() {
                    s.input(Msg::Mask(MaskMsg::Edit(m)));
                }
            }
        };
        let slider = |label: String, min: f64, max: f64, default: f64, digits, track, f: Box<dyn Fn(f32) -> Edit>| {
            let sl = Slider::new(&label, min, max, default, digits, track);
            let send = send.clone();
            sl.connect(move |v| send(f(v as f32)));
            sl
        };

        // ---------------- the tools and the photo's masks
        let tool_row = gtk::Box::builder().homogeneous(true).spacing(4).css_classes(["slider-row"]).build();
        let tool = |icon: &str, name: &str| {
            let content = vbox(4);
            content.append(&gtk::Image::from_icon_name(icon));
            let label = gtk::Label::builder().label(name).css_classes(["caption"]).build();
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            content.append(&label);
            content
        };
        let ai_tool = |icon: &str, name: &str| {
            let badge = ai_badge();
            badge.set_halign(gtk::Align::End);
            badge.set_valign(gtk::Align::Start);
            let o = gtk::Overlay::builder().child(&tool(icon, name)).build();
            o.add_overlay(&badge);
            o
        };
        // What AI finds, the most asked for at hand.
        let ai_row = gtk::Box::builder().homogeneous(true).spacing(4).css_classes(["slider-row"]).build();
        let (main, more) = Concept::ALL.split_at(Concept::MAIN);
        for &c in main {
            let k = Kind::Ai(c);
            let b = gtk::Button::builder()
                .child(&ai_tool(&kind_icon(k), &kind_name(k)))
                .tooltip_text(kind_tip(k))
                .css_classes(["mask-tool"])
                .build();
            b.update_property(&[gtk::accessible::Property::Label(&kind_tip(k))]);
            let send = send.clone();
            b.connect_clicked(move |_| send(Edit::Arm(k, Target::New)));
            ai_row.append(&b);
        }
        let more: Vec<_> = more.iter().map(|c| Kind::Ai(*c)).collect();
        let more_button = gtk::MenuButton::builder()
            .child(&ai_tool("rawvibes-ai-symbolic", &gettext("More")))
            .popover(&kinds_menu(&more, Target::New, &send))
            .tooltip_text(gettext("More things AI finds in the photo"))
            .css_classes(["mask-more"])
            .build();
        ai_row.append(&more_button);
        let tools: Vec<_> = Kind::ALL
            .into_iter()
            .map(|k| {
                let content = tool(&kind_icon(k), &kind_name(k));
                let b = gtk::ToggleButton::builder()
                    .child(&content)
                    .tooltip_text(kind_tip(k))
                    .css_classes(["mask-tool"])
                    .build();
                b.update_property(&[gtk::accessible::Property::Label(&kind_tip(k))]);
                let send = send.clone();
                b.connect_clicked(move |_| send(Edit::Arm(k, Target::New)));
                tool_row.append(&b);
                (k, b)
            })
            .collect();
        let hint = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["caption", "mask-hint"]).build();
        let list = gtk::ListBox::builder().css_classes(["navigation-sidebar", "mask-list"]).build();
        list.update_property(&[gtk::accessible::Property::Label(&gettext("Masks"))]);
        let snd = send.clone();
        list.connect_row_selected(move |_, r| {
            if let Some(r) = r {
                snd(Edit::Select(r.index() as usize));
            }
        });
        // Pointing at a mask shows where it acts. On the list: its rows are rebuilt under the pointer.
        let motion = gtk::EventControllerMotion::new();
        let (s, l, last) = (sender.clone(), list.clone(), Cell::new(None));
        let peek = Rc::new(move |row: Option<usize>| {
            if last.replace(row) != row {
                s.input(Msg::Mask(MaskMsg::Edit(Edit::Peek(row))));
            }
        });
        let p = peek.clone();
        motion.connect_motion(move |_, _, y| p(l.row_at_y(y as i32).map(|r| r.index() as usize)));
        motion.connect_leave(move |_| peek(None));
        list.add_controller(motion);
        let show = icon_toggle("view-reveal-symbolic", &gettext("Show the overlay (O)"), true);
        let snd = send.clone();
        show.connect_toggled(move |b| snd(Edit::Show(b.is_active())));
        let tint_names =
            [gettext("Red overlay"), gettext("Green overlay"), gettext("Blue overlay"), gettext("White overlay")];
        let swatches = gtk::Box::builder().spacing(2).valign(gtk::Align::Center).build();
        let mut tints: Vec<gtk::ToggleButton> = Vec::new();
        for (i, tip) in tint_names.iter().enumerate() {
            let dot = gtk::Box::builder().css_classes(["mask-dot", &format!("tint-{i}")]).build();
            let b = gtk::ToggleButton::builder()
                .child(&dot)
                .tooltip_text(tip)
                .css_classes(["flat", "circular", "mask-tint"])
                .build();
            b.update_property(&[gtk::accessible::Property::Label(tip)]);
            b.set_group(tints.first());
            b.set_active(i == 0);
            let snd = send.clone();
            b.connect_toggled(move |b| {
                if b.is_active() {
                    snd(Edit::Tint(i));
                }
            });
            swatches.append(&b);
            tints.push(b);
        }
        let mask_row = gtk::Box::builder().spacing(6).css_classes(["slider-row"]).build();
        mask_row
            .append(&gtk::Label::builder().label(gettext("Overlay on the photo")).xalign(0.0).hexpand(true).build());
        mask_row.append(&swatches);
        mask_row.append(&show);
        let top = vbox(8);
        let ai_box = AiStatus::new(sender, |get| Msg::Mask(MaskMsg::Model(get)));
        top.append(&tool_row);
        top.append(&ai_row);
        top.append(&ai_box.root);
        top.append(&hint);
        top.append(&list);
        top.append(&mask_row);

        // ---------------- the selected mask's shapes
        let name = gtk::EditableLabel::builder().css_classes(["heading"]).hexpand(true).build();
        name.set_tooltip_text(Some(&gettext("Click to rename (F2)")));
        name.update_property(&[gtk::accessible::Property::Label(&gettext("Mask name"))]);
        let snd = send.clone();
        name.connect_editing_notify(move |n| {
            if !n.is_editing() {
                snd(Edit::Rename(n.text().trim().to_string()));
            }
        });
        let parts = gtk::ListBox::builder().css_classes(["navigation-sidebar", "mask-list"]).build();
        parts.update_property(&[gtk::accessible::Property::Label(&gettext("Shapes"))]);
        let snd = send.clone();
        parts.connect_row_selected(move |_, r| {
            if let Some(r) = r {
                snd(Edit::Part(r.index() as usize));
            }
        });
        let combine = gtk::Box::builder().homogeneous(true).css_classes(["linked", "slider-row"]).build();
        let every: Vec<_> = Kind::ALL.into_iter().chain(Concept::ALL.map(Kind::Ai)).collect();
        for mode in Mode::ALL {
            let pop = kinds_menu(&every, Target::Part(mode), &send);
            let content = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
            content.append(&gtk::Image::from_icon_name(&mode_icon(mode)));
            content.append(&gtk::Label::builder().label(mode_name(mode)).css_classes(["caption"]).build());
            combine.append(
                &gtk::MenuButton::builder()
                    .child(&content)
                    .popover(&pop)
                    .tooltip_text(match mode {
                        Mode::Add => gettext("Add a shape to the mask"),
                        Mode::Subtract => gettext("Take a shape out of the mask"),
                        Mode::Intersect => gettext("Keep only the mask inside a shape"),
                    })
                    .build(),
            );
        }
        let erase = adw::ToggleGroup::builder().homogeneous(true).build();
        for (id, label, icon) in
            [("paint", gettext("Paint"), "rawvibes-brush-symbolic"), ("erase", gettext("Erase"), "edit-clear-symbolic")]
        {
            erase.add(adw::Toggle::builder().name(id).label(&label).icon_name(icon).build());
        }
        erase.set_tooltip_text(Some(&gettext("Hold Alt to do the other one")));
        let snd = send.clone();
        erase.connect_active_name_notify(move |g| snd(Edit::Erase(g.active_name().as_deref() == Some("erase"))));
        let brush_box = vbox(4);
        let erase_row = vbox(0);
        erase_row.add_css_class("slider-row");
        erase_row.append(&erase);
        brush_box.append(&erase_row);
        let brush: Vec<_> = [
            (BrushField::Size, gettext("Size"), 5.0, Editor::default().brush.size() as f64),
            (BrushField::Feather, gettext("Feather"), 0.0, 60.0),
            (BrushField::Flow, gettext("Flow"), 1.0, 100.0),
            (BrushField::Edges, gettext("Edge sensitivity"), 1.0, 50.0),
        ]
        .into_iter()
        .map(|(f, label, min, default)| {
            let s = slider(label, min, 100.0, default, 0, None, Box::new(move |v| Edit::Brush(f, v)));
            brush_box.append(&s.root);
            (f, s)
        })
        .collect();
        let follow = gtk::Switch::builder().valign(gtk::Align::Center).build();
        follow.update_property(&[gtk::accessible::Property::Label(&gettext("Follow edges"))]);
        let snd = send.clone();
        follow.connect_active_notify(move |s| snd(Edit::Follow(s.is_active())));
        let follow_row = gtk::Box::builder()
            .spacing(6)
            .css_classes(["slider-row"])
            .tooltip_text(gettext("Paint only what is like the colour under the centre of the brush (A)"))
            .build();
        follow_row.append(&gtk::Label::builder().label(gettext("Follow edges")).xalign(0.0).hexpand(true).build());
        follow_row.append(&follow);
        // Above how closely it does, the last slider.
        brush_box.insert_child_after(&follow_row, brush.iter().rev().nth(1).map(|(_, s)| &s.root));
        let clear = gtk::Button::builder().label(gettext("Clear strokes")).css_classes(["flat"]).build();
        let snd = send.clone();
        clear.connect_clicked(move |_| snd(Edit::ClearBrush));
        brush_box.append(&clear);
        let pick_content = adw::ButtonContent::builder()
            .icon_name("color-select-symbolic")
            .label(gettext("Pick another colour"))
            .build();
        let pick = gtk::ToggleButton::builder().child(&pick_content).css_classes(["slider-row"]).build();
        let snd = send.clone();
        pick.connect_clicked(move |_| snd(Edit::Arm(Kind::Color, Target::Replace)));
        let mask = vbox(6);
        mask.append(&parts);
        mask.append(&combine);
        mask.append(&pick);
        mask.append(&brush_box);
        let fields: Vec<_> = [
            (PartField::Grow, gettext("Expand or contract"), 0.0),
            (PartField::Soft, gettext("Feather"), 0.0),
            (PartField::Low, gettext("Darkest tone"), 60.0),
            (PartField::High, gettext("Brightest tone"), 100.0),
            (PartField::Range, gettext("Range"), 25.0),
            (PartField::Feather, gettext("Feather"), 50.0),
            (PartField::Opacity, gettext("Opacity"), 100.0),
        ]
        .into_iter()
        .map(|(f, label, default)| {
            let min = if f == PartField::Grow { -100.0 } else { 0.0 };
            let s = slider(label, min, 100.0, default, 0, None, Box::new(move |v| Edit::Field(f, v)));
            mask.append(&s.root);
            (f, s)
        })
        .collect();

        // ---------------- what it does: the grading tools (the Grade tab's), and detail
        let amount = slider(gettext("Amount"), 0.0, 100.0, 100.0, 0, None, Box::new(Edit::Amount));
        let (deblur_box, detail_box) = (vbox(4), vbox(4));
        let details: Vec<_> = DetailField::ALL
            .into_iter()
            .map(|f| {
                let label = match f {
                    DetailField::Clarity => gettext("Clarity"),
                    DetailField::Sharpness => gettext("Sharpness"),
                    DetailField::Dehaze => gettext("Dehaze"),
                    DetailField::Noise => gettext("Luminance noise"),
                    DetailField::ColorNoise => gettext("Colour noise"),
                    DetailField::Defringe => gettext("Defringe"),
                    DetailField::DeblurMotion => gettext("Motion blur"),
                    DetailField::DeblurFocus => gettext("Out of focus"),
                };
                let s = slider(label, f.min() as f64, 100.0, 0.0, 0, None, Box::new(move |v| Edit::Detail(f, v)));
                let deblurs = matches!(f, DetailField::DeblurMotion | DetailField::DeblurFocus);
                (if deblurs { &deblur_box } else { &detail_box }).append(&s.root);
                (f, s)
            })
            .collect();
        let deblur_here = AiStatus::new(sender, Msg::DeblurModel);
        deblur_box.append(&deblur_here.root);
        let reset = icon_button("edit-undo-symbolic", &gettext("Reset the adjustments"));
        let snd = send.clone();
        reset.connect_clicked(move |_| snd(Edit::ResetAdjust));
        let head = gtk::Box::builder().spacing(6).css_classes(["mask-name"]).build();
        head.append(&name);
        head.append(&reset);
        let detail = vbox(12);
        detail.append(&crate::phase_label(&gettext("Detail")));
        detail.append(&section_with(&gettext("Deblur"), &deblur_box, &[ai_badge().upcast()], true));
        detail.append(&section_with(&gettext("Presence and noise"), &detail_box, &[], true));
        let grain = slider(gettext("Grain"), -100.0, 100.0, 0.0, 0, None, Box::new(Edit::Grain));
        let grading = vbox(0);
        grading.add_css_class("mask-tools");
        let selected = vbox(12);
        selected.append(&head);
        selected.append(&amount.root);
        selected.append(&section_with(&gettext("Shapes"), &mask, &[], true));
        selected.append(&grading);
        selected.append(&detail);
        selected.append(&crate::phase_label(&gettext("Effects")));
        let effects = vbox(4);
        effects.append(&grain.root);
        selected.append(&section_with(&gettext("Film grain"), &effects, &[], true));
        // Double-click a mask to name it, as in other editors.
        // Before the list's own clicks, and after they moved the focus.
        let twice = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let (n, l) = (name.clone(), list.clone());
        twice.connect_pressed(move |_, times, x, y| {
            let at = l.pick(x, y, gtk::PickFlags::DEFAULT);
            let button = at.is_some_and(|w| w.is::<gtk::Button>() || w.ancestor(gtk::Button::static_type()).is_some());
            if times == 2 && !button {
                let n = n.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || rename(&n));
            }
        });
        list.add_controller(twice);
        let root = vbox(12);
        root.append(&section_with(&gettext("Masks"), &top, &[], true));
        root.append(&selected);

        let overlay = gtk::DrawingArea::builder().visible(false).build();
        add_pointer(&overlay, &canvas, sender);
        let ui = Self {
            root,
            overlay,
            canvas,
            show,
            tints,
            tools,
            hint,
            ai: Default::default(),
            deblur: Default::default(),
            ai_box,
            deblur_here,
            deblur_box: AiStatus::new(sender, Msg::DeblurModel),
            list,
            selected,
            name,
            parts,
            fields,
            brush_box,
            brush,
            erase,
            follow,
            pick,
            amount,
            details,
            detail,
            grain,
            grading,
            syncing,
            sender: sender.clone(),
            listed: Default::default(),
        };
        ui.sync();
        ui
    }

    /// The AI masks are up to something else.
    pub fn set_ai(&self, s: AiMasks) {
        self.ai.replace(Some(s));
        self.show_ai();
    }

    /// The deblurring is.
    pub fn set_deblur(&self, s: Deblur) {
        let fraction = if let Deblur::Downloading(_, f) | Deblur::Running(f) = s { Some(f) } else { None };
        let (missing, downloading) = (matches!(s, Deblur::Missing(..)), matches!(s, Deblur::Downloading(..)));
        for b in [&self.deblur_here, &self.deblur_box] {
            b.show(deblur_text(&s), fraction, missing, downloading);
        }
        self.deblur.replace(s);
    }

    /// Another photo: what was said of the last one is no more; a download goes on.
    pub fn forget_ai(&self) {
        self.ai.borrow_mut().take_if(|s| !matches!(s, AiMasks::Downloading(..)));
        self.show_ai();
        let downloading = matches!(*self.deblur.borrow(), Deblur::Downloading(..));
        if !downloading {
            self.set_deblur(Deblur::Idle);
        }
    }

    fn show_ai(&self) {
        let s = self.ai.borrow();
        let fraction = if let Some(AiMasks::Downloading(_, f)) = *s { Some(f) } else { None };
        let wanted = !rawvibes_core::masks::concepts(&self.canvas.borrow().masks, false).is_empty();
        let text = s.as_ref().filter(|_| wanted || fraction.is_some()).and_then(ai_text);
        self.ai_box.show(text, fraction, matches!(*s, Some(AiMasks::Missing(_))), fraction.is_some());
    }

    /// Every control as the masks and the tool in hand are.
    pub fn sync(&self) {
        self.show_ai();
        self.syncing.set(true);
        let c = self.canvas.borrow();
        let (e, masks) = (&c.editor, &c.masks[..]);
        let armed_new = e.armed.filter(|a| a.1 == Target::New).map(|a| a.0);
        for (k, b) in &self.tools {
            b.set_active(armed_new == Some(*k));
        }
        let hint = match e.armed {
            Some((Kind::Linear, _)) => Some(gettext(
                "Drag on the photo from where the mask acts to where it fades out. Shift keeps it straight.",
            )),
            Some((Kind::Radial, _)) => Some(gettext("Drag on the photo from the centre out. Shift makes a circle.")),
            Some((Kind::Color, _)) => Some(gettext("Click the colour on the photo.")),
            _ if masks.is_empty() => {
                Some(gettext("Edit only a part of the photo: pick a shape and draw it on the photo."))
            }
            _ if e.painting(masks) && e.brush.follow => Some(gettext(
                "Keep the centre of the brush on what to paint: it stops where the colour changes. Alt erases.",
            )),
            _ if e.painting(masks) => {
                Some(gettext("Paint on the photo. Alt erases, [ and ] change the size, Ctrl+wheel too."))
            }
            _ => None,
        };
        self.hint.set_visible(hint.is_some());
        self.hint.set_label(&hint.unwrap_or_default());
        self.show.set_active(e.show);
        self.show.set_icon_name(if e.show { "view-reveal-symbolic" } else { "view-conceal-symbolic" });
        self.tints[e.tint].set_active(true);
        self.list.set_visible(!masks.is_empty());
        self.fill_list(masks, e.mask);

        let selected = e.mask.and_then(|i| Some((i, masks.get(i)?)));
        self.selected.set_visible(selected.is_some());
        if let Some((i, f)) = selected {
            if !self.name.is_editing() {
                self.name.set_text(&name(masks, i));
            }
            self.fill_parts(f, e.part);
            let shape = f.parts.get(e.part).map(|p| &p.shape);
            for (field, s) in &self.fields {
                // One shape alone: its opacity would only be the mask's amount again.
                let shown = *field != PartField::Opacity || f.parts.len() > 1;
                let v = f.parts.get(e.part).filter(|_| shown).and_then(|p| p.field(*field));
                s.root.set_visible(v.is_some());
                s.adj.set_value(v.unwrap_or(0.0) as f64);
            }
            self.brush_box.set_visible(matches!(shape, Some(Shape::Brush { .. })));
            self.pick.set_visible(matches!(shape, Some(Shape::Color { .. })));
            self.pick.set_active(e.armed.is_some_and(|a| a.1 == Target::Replace));
            self.amount.adj.set_value(f.amount as f64);
            self.grain.adj.set_value(f.adjust.grain as f64);
            for (field, s) in &self.details {
                s.adj.set_value(f.detail.value(*field) as f64);
            }
        }
        for (field, s) in &self.brush {
            s.adj.set_value(match field {
                BrushField::Size => e.brush.size(),
                BrushField::Feather => e.brush.feather,
                BrushField::Flow => e.brush.flow,
                BrushField::Edges => e.brush.edges,
            } as f64);
            s.root.set_visible(*field != BrushField::Edges || e.brush.follow);
        }
        self.follow.set_active(e.brush.follow);
        self.erase.set_active_name(Some(if e.brush.erase { "erase" } else { "paint" }));
        self.overlay.queue_draw();
        self.syncing.set(false);
    }

    /// Whether list `i` now shows something else than `key`.
    fn relist(&self, i: usize, key: String) -> bool {
        let shown = &mut self.listed.borrow_mut()[i];
        let changed = *shown != key;
        *shown = key;
        changed
    }

    fn fill_list(&self, masks: &[Mask], selected: Option<usize>) {
        let key: Vec<_> =
            (0..masks.len()).map(|i| (name(masks, i), masks[i].parts[0].shape.kind(), masks[i].on)).collect();
        if !self.relist(0, format!("{selected:?} {key:?}")) {
            return;
        }
        self.list.remove_all();
        for (i, f) in masks.iter().enumerate() {
            let b = row_box(f.parts[0].shape.kind(), &name(masks, i));
            if !f.on {
                b.add_css_class("bypassed");
            }
            for (icon, tip, msg) in [
                ("edit-copy-symbolic", gettext("Duplicate"), Edit::Duplicate(i)),
                ("user-trash-symbolic", gettext("Delete (Del)"), Edit::Delete(i)),
            ] {
                let button = icon_button(icon, &tip);
                button.add_css_class("mask-action");
                let s = self.sender.clone();
                button.connect_clicked(move |_| s.input(Msg::Mask(MaskMsg::Edit(msg.clone()))));
                b.append(&button);
            }
            let icon = if f.on { "view-reveal-symbolic" } else { "view-conceal-symbolic" };
            let eye = icon_button(icon, &if f.on { gettext("Switch off") } else { gettext("Switch on") });
            let (s, on) = (self.sender.clone(), f.on);
            eye.connect_clicked(move |_| s.input(Msg::Mask(MaskMsg::Edit(Edit::On(i, !on)))));
            b.append(&eye);
            let row = gtk::ListBoxRow::builder().child(&b).build();
            self.list.append(&row);
            if selected == Some(i) {
                self.list.select_row(Some(&row));
            }
        }
    }

    fn fill_parts(&self, f: &Mask, selected: usize) {
        let key: Vec<_> = f.parts.iter().map(|p| (p.shape.kind(), p.mode, p.invert)).collect();
        if !self.relist(1, format!("{selected} {key:?}")) {
            return;
        }
        self.parts.remove_all();
        for (i, p) in f.parts.iter().enumerate() {
            let b = row_box(p.shape.kind(), &kind_name(p.shape.kind()));
            let invert = icon_toggle("rawvibes-invert-symbolic", &gettext("Invert"), p.invert);
            let s = self.sender.clone();
            invert.connect_toggled(move |t| s.input(Msg::Mask(MaskMsg::Edit(Edit::PartInvert(i, t.is_active())))));
            // The first shape starts the mask; each after it says how it combines, and can go.
            if i > 0 {
                let next = p.mode.next();
                let mode = icon_button(&mode_icon(p.mode), &gettext!("{}: click to change", mode_name(p.mode)));
                let s = self.sender.clone();
                mode.connect_clicked(move |_| s.input(Msg::Mask(MaskMsg::Edit(Edit::PartMode(i, next)))));
                b.prepend(&mode);
            }
            b.append(&invert);
            if f.parts.len() > 1 {
                let remove = icon_button("user-trash-symbolic", &gettext("Remove from the mask"));
                let s = self.sender.clone();
                remove.connect_clicked(move |_| s.input(Msg::Mask(MaskMsg::Edit(Edit::PartRemove(i)))));
                b.append(&remove);
            }
            let row = gtk::ListBoxRow::builder().child(&b).build();
            self.parts.append(&row);
            if selected == i {
                self.parts.select_row(Some(&row));
            }
        }
    }
}

/// A point of the overlay in device pixels of the picture area, and back.
fn to_area(w: &impl IsA<gtk::Widget>, x: f64, y: f64) -> [f32; 2] {
    let sf = w.scale_factor() as f64;
    [((x - CANVAS_MARGIN) * sf) as f32, ((y - CANVAS_MARGIN) * sf) as f32]
}

/// The tools on the canvas: drawing, dragging and painting the masks, and their outlines.
fn add_pointer(overlay: &gtk::DrawingArea, canvas: &Rc<RefCell<Canvas>>, sender: &ComponentSender<App>) {
    // The pointer, while it is over the photo.
    let pointer: Rc<Cell<Option<(f64, f64)>>> = Rc::default();
    let tol = |o: &gtk::DrawingArea, v: &View| GRAB as f32 * o.scale_factor() as f32 / v.unit();

    let (c, ptr) = (canvas.clone(), pointer.clone());
    overlay.set_draw_func(move |o, cr, _, _| draw(o, cr, &c.borrow(), ptr.get()));

    let motion = gtk::EventControllerMotion::new();
    let (c, ptr, o) = (canvas.clone(), pointer.clone(), overlay.clone());
    let moved = move |x: f64, y: f64| {
        ptr.set(Some((x, y)));
        let c = c.borrow();
        let Some(v) = c.view else { return };
        let (p, tol) = (v.image(to_area(&o, x, y)), tol(&o, &v));
        o.set_cursor_from_name(c.editor.cursor(&c.masks, p, tol));
        o.queue_draw();
    };
    let m = moved.clone();
    motion.connect_enter(move |_, x, y| m(x, y));
    motion.connect_motion(move |_, x, y| moved(x, y));
    let (ptr, o) = (pointer, overlay.clone());
    motion.connect_leave(move |_| {
        ptr.set(None);
        o.queue_draw();
    });
    overlay.add_controller(motion);

    let drag = gtk::GestureDrag::new();
    let held = |g: &gtk::GestureDrag, m: gdk::ModifierType| g.current_event_state().contains(m);
    let at = |g: &gtk::GestureDrag, o: &gtk::DrawingArea, dx: f64, dy: f64| {
        g.start_point().map(|(x, y)| to_area(o, x + dx, y + dy))
    };
    let (cv, o, s) = (canvas.clone(), overlay.clone(), sender.clone());
    drag.connect_drag_begin(move |g, x, y| {
        let mut c = cv.borrow_mut();
        let Some(v) = c.view else { return };
        let p = v.image(to_area(&o, x, y));
        let lab = c.color(p);
        let Canvas { editor, masks, .. } = &mut *c;
        if editor.press(masks, p, tol(&o, &v), held(g, gdk::ModifierType::ALT_MASK), || lab) {
            // Ours: the canvas must not pan, nor a double click zoom.
            g.set_state(gtk::EventSequenceState::Claimed);
            o.queue_draw();
            s.input(Msg::Mask(MaskMsg::Pointer(true)));
        }
    });
    let (cv, o, s) = (canvas.clone(), overlay.clone(), sender.clone());
    drag.connect_drag_update(move |g, dx, dy| {
        let mut c = cv.borrow_mut();
        let (Some(v), Some(q)) = (c.view, at(g, &o, dx, dy)) else { return };
        let Canvas { editor, masks, .. } = &mut *c;
        if editor.motion(masks, v.image(q), held(g, gdk::ModifierType::SHIFT_MASK)) {
            o.queue_draw();
            s.input(Msg::Mask(MaskMsg::Pointer(false)));
        }
    });
    let (cv, o, s) = (canvas.clone(), overlay.clone(), sender.clone());
    drag.connect_drag_end(move |g, dx, dy| {
        let mut c = cv.borrow_mut();
        let (Some(v), Some(q)) = (c.view, at(g, &o, dx, dy)) else { return };
        let Canvas { editor, masks, .. } = &mut *c;
        if editor.release(masks, v.image(q), 4.0 * o.scale_factor() as f32 / v.unit()) {
            o.queue_draw();
            s.input(Msg::Mask(MaskMsg::Pointer(true)));
        }
    });
    overlay.add_controller(drag);

    // Ctrl+wheel: the brush's size; Shift+wheel: its feather. The plain wheel zooms.
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let (c, s) = (canvas.clone(), sender.clone());
    scroll.connect_scroll(move |ctl, dx, dy| {
        let c = c.borrow();
        let (state, d) = (ctl.current_event_state(), (if dy == 0.0 { dx } else { dy }) as f32);
        let field = if state.contains(gdk::ModifierType::CONTROL_MASK) {
            (BrushField::Size, c.editor.brush.size() - 4.0 * d)
        } else if state.contains(gdk::ModifierType::SHIFT_MASK) {
            (BrushField::Feather, (c.editor.brush.feather - 5.0 * d).clamp(0.0, 100.0))
        } else {
            return glib::Propagation::Proceed;
        };
        if !c.editor.painting(&c.masks) {
            return glib::Propagation::Proceed;
        }
        s.input(Msg::Mask(MaskMsg::Edit(Edit::Brush(field.0, field.1))));
        glib::Propagation::Stop
    });
    overlay.add_controller(scroll);
}

/// The pins, the selected shape's lines and handles, the brush. Only with the pointer on the photo:
/// while the sliders are used nothing covers it.
fn draw(o: &gtk::DrawingArea, cr: &cairo::Context, c: &Canvas, pointer: Option<(f64, f64)>) {
    let (Some(v), Some((px, py))) = (c.view, pointer) else { return };
    let sf = o.scale_factor() as f64;
    let at = |p: [f32; 2]| {
        let [x, y] = v.canvas(p).map(|v| v as f64 / sf + CANVAS_MARGIN);
        (x, y)
    };
    // A light line on a dark one: seen on any photo.
    let stroke = |cr: &cairo::Context, dashed: bool| {
        cr.set_dash(&[], 0.0);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
        cr.set_line_width(3.5);
        let _ = cr.stroke_preserve();
        if dashed {
            cr.set_dash(&[5.0, 4.0], 0.0);
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    };
    let dot = |(x, y): (f64, f64), r: f64, rgb: [f64; 3]| {
        cr.new_path();
        cr.arc(x, y, r, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(rgb[0], rgb[1], rgb[2], 1.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.6);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
    };
    let e = &c.editor;
    if e.painting(&c.masks) {
        let r = e.brush.radius as f64 * v.unit() as f64 / sf;
        cr.arc(px, py, r, 0.0, std::f64::consts::TAU);
        stroke(cr, false);
        let inner = r * (1.0 - e.brush.feather as f64 / 100.0);
        if inner > 2.0 && e.brush.feather > 0.0 {
            cr.arc(px, py, inner, 0.0, std::f64::consts::TAU);
            stroke(cr, true);
        }
        // Plus paints, minus erases.
        cr.move_to(px - 4.0, py);
        cr.line_to(px + 4.0, py);
        if !e.brush.erase {
            cr.move_to(px, py - 4.0);
            cr.line_to(px, py + 4.0);
        }
        stroke(cr, false);
        // What it paints is like what is here.
        if e.brush.follow {
            cr.new_path();
            cr.arc(px, py, 8.0, 0.0, std::f64::consts::TAU);
            stroke(cr, false);
        }
        return;
    }
    if e.armed.is_some() {
        return;
    }
    for (i, f) in c.masks.iter().enumerate() {
        if Some(i) != e.mask
            && let Some(p) = f.anchor()
        {
            dot(at(p), 6.0, if f.on { [0.85; 3] } else { [0.45; 3] });
        }
    }
    let Some(part) = e.current(&c.masks) else { return };
    for (line, dashed) in part.shape.outline() {
        cr.new_path();
        for p in line {
            let (x, y) = at(p);
            cr.line_to(x, y);
        }
        stroke(cr, dashed);
    }
    let accent = adw::StyleManager::default().accent_color_rgba();
    let accent = [accent.red(), accent.green(), accent.blue()].map(|v| v as f64);
    for (grip, p) in part.shape.grips() {
        let moves = grip == rawvibes_core::masks::Grip::Move;
        dot(at(p), if moves { 7.0 } else { 5.5 }, if moves { accent } else { [1.0; 3] });
    }
}

/// The mask colours' swatches, as the overlay shows them.
pub fn tint_css() -> String {
    TINTS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let [r, g, b] = c.map(|v| (v * 255.0).round());
            format!(".tint-{i} {{ background-color: rgb({r},{g},{b}); }}\n")
        })
        .collect()
}
