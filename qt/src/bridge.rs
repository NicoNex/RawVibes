//! The one QObject QML talks to: the editor's state as JSON (`state`), commands (`cmd`), translations (`tr`),
//! and the image provider frames are stored in.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("images.h");
        /// Stores an RGBA8 (RGBA16F with `half`) frame under `key` for image://rv/<key>/<generation>.
        fn rv_set_image(key: &str, pixels: Vec<u8>, width: u32, height: u32, half: bool);
        /// Forgets the frame under `key`.
        fn rv_drop(key: &str);
        /// Makes the frame under `key` a third the size, out of sight.
        fn rv_shrink(key: &str);
        fn rv_install_images(engine: Pin<&mut QQmlApplicationEngine>);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, state)]
        #[qproperty(QString, constants)]
        /// The LUT browser's cards, as JSON: apart from `state`, which changes far more often.
        #[qproperty(QString, gallery)]
        /// The filmstrip's cards, likewise.
        #[qproperty(QString, roll)]
        /// The library, and its photos, likewise.
        #[qproperty(QString, library)]
        #[qproperty(QString, library_photos, cxx_name = "libraryPhotos")]
        /// The frames in the image provider: key → generation, as JSON (apart from `state`: a frame changes nothing else).
        #[qproperty(QString, frames)]
        /// The same for the frames each render replaces (photo, HDR, scopes, lab): see `app::is_live`.
        #[qproperty(QString, live)]
        type Backend = super::BackendRust;

        /// Writes pending edits and stops the GPU worker, now: the window is going.
        #[qinvokable]
        fn shutdown(self: Pin<&mut Backend>);

        /// A command from the UI: its name and JSON arguments.
        #[qinvokable]
        fn cmd(self: Pin<&mut Backend>, name: &QString, args: &QString);

        /// `text` translated with the GTK UI's gettext catalogue.
        #[qinvokable]
        fn tr(self: &Backend, text: &QString) -> QString;

        /// A message for the user; `action` labels an optional button that sends command `id`.
        #[qsignal]
        fn toast(self: Pin<&mut Backend>, text: QString, action: QString, id: i32);

        /// Asks QML to open a dialog (`kind`: open, save, folder…) with JSON options.
        #[qsignal]
        fn dialog(self: Pin<&mut Backend>, kind: QString, options: QString);
    }

    impl cxx_qt::Threading for Backend {}
    impl cxx_qt::Initialize for Backend {}
}

use crate::app::{App, Msg};
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

pub use qobject::{rv_drop, rv_install_images, rv_set_image, rv_shrink};

#[derive(Default)]
pub struct BackendRust {
    state: QString,
    constants: QString,
    gallery: QString,
    roll: QString,
    library: QString,
    library_photos: QString,
    frames: QString,
    live: QString,
    app: Option<Box<App>>,
    /// A publish is queued: the messages before it share it.
    flush_queued: bool,
}

/// Where worker threads and timers send their messages: the Qt thread, through the backend.
#[derive(Clone)]
pub struct Tx(cxx_qt::CxxQtThread<qobject::Backend>);

impl Tx {
    pub fn send(&self, msg: Msg) {
        // The backend is gone only while the app quits: nothing left to tell.
        let _ = self.0.queue(move |b| b.handle(msg));
    }
}

impl cxx_qt::Initialize for qobject::Backend {
    fn initialize(mut self: Pin<&mut Self>) {
        let tx = Tx(self.qt_thread());
        let mut app = App::new(tx);
        // QML's first bindings read a whole state, not an empty one.
        let crate::app::Published { state, gallery, library, .. } = app.publish();
        self.as_mut().rust_mut().app = Some(Box::new(app));
        if let Some(state) = state {
            self.as_mut().set_state(QString::from(&state));
        }
        if let Some(gallery) = gallery {
            self.as_mut().set_gallery(QString::from(&gallery));
        }
        if let Some(library) = library {
            self.as_mut().set_library(QString::from(&library));
        }
        self.set_constants(QString::from(&crate::view::constants().to_string()));
    }
}

impl qobject::Backend {
    fn cmd(self: Pin<&mut Self>, name: &QString, args: &QString) {
        let args: serde_json::Value = serde_json::from_str(&args.to_string()).unwrap_or(serde_json::Value::Null);
        match crate::app::command(&name.to_string(), &args) {
            // Queued, not run now: QML may be evaluating a binding that reads the state this changes.
            Some(msg) => {
                let _ = self.qt_thread().queue(move |b| b.handle(msg));
            }
            None => eprintln!("rawvibes-qt: unknown command {name} {args}"),
        }
    }

    fn shutdown(self: Pin<&mut Self>) {
        // Not queued: the event loop may not run again once the window closes.
        self.handle(Msg::Close);
    }

    fn tr(&self, text: &QString) -> QString {
        QString::from(&crate::i18n::gettext(&text.to_string()))
    }

    /// Runs `msg` through the editor; what it changed is published once the messages queued with it have run too.
    pub fn handle(mut self: Pin<&mut Self>, msg: Msg) {
        self.as_mut().with_app(|app| app.update(msg));
        if !std::mem::replace(&mut self.as_mut().rust_mut().flush_queued, true) {
            let _ = self.qt_thread().queue(|b| b.flush());
        }
    }

    /// `f` on the editor, out of the object so signals it causes may call back in.
    fn with_app<R>(mut self: Pin<&mut Self>, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        let mut app = self.as_mut().rust_mut().app.take()?;
        // A panic reaching the FFI boundary aborts, losing unsaved edits: report it and keep the editor.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut app))).ok();
        self.as_mut().rust_mut().app = Some(app);
        r
    }

    /// Publishes the state and frames, and shows the toasts and dialogs, the last messages left.
    fn flush(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().flush_queued = false;
        let Some(crate::app::Published {
            state,
            gallery,
            library,
            library_photos,
            roll,
            frames,
            live,
            toasts,
            dialogs,
        }) = self.as_mut().with_app(App::publish)
        else {
            return;
        };
        if let Some(state) = state {
            self.as_mut().set_state(QString::from(&state));
        }
        if let Some(gallery) = gallery {
            self.as_mut().set_gallery(QString::from(&gallery));
        }
        if let Some(photos) = library_photos {
            self.as_mut().set_library_photos(QString::from(&photos));
        }
        if let Some(library) = library {
            self.as_mut().set_library(QString::from(&library));
        }
        if let Some(roll) = roll {
            self.as_mut().set_roll(QString::from(&roll));
        }
        if let Some(frames) = frames {
            self.as_mut().set_frames(QString::from(&frames));
        }
        if let Some(live) = live {
            self.as_mut().set_live(QString::from(&live));
        }
        for (text, action, id) in toasts {
            self.as_mut().toast(QString::from(&text), QString::from(&action), id);
        }
        for (kind, options) in dialogs {
            self.as_mut().dialog(QString::from(&kind), QString::from(&options));
        }
    }
}
