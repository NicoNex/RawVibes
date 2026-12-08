#![recursion_limit = "512"]
// Windows: a release build opens no console window next to the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! RawVibes with a Qt 6 / QML interface, alongside the GTK one: the same core and edits.

mod app;
mod bridge;
mod hdr;
mod i18n;
mod instance;
mod settings;
mod timers;
mod view;

use cxx_qt::casting::Upcast;
use cxx_qt_lib::QQuickStyle;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQmlEngine, QString, QUrl};

/// A Vulkan driver is installed (an ICD manifest where the loader looks): Qt Quick can render with it.
#[cfg(target_os = "linux")]
fn vulkan_driver() -> bool {
    let has = |d: &str| std::fs::read_dir(d).is_ok_and(|mut e| e.next().is_some());
    std::env::var_os("VK_ICD_FILENAMES").is_some()
        || ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d", "/usr/local/share/vulkan/icd.d"].into_iter().any(has)
}

fn main() {
    // HDR swapchains exist on Vulkan, Metal and D3D, not OpenGL (Qt Quick's default on Linux);
    // the GPU core already needs Vulkan there.
    #[cfg(target_os = "linux")]
    if std::env::var_os("QSG_RHI_BACKEND").is_none() && vulkan_driver() {
        // SAFETY: first thing in main, before Qt or any other thread starts.
        unsafe { std::env::set_var("QSG_RHI_BACKEND", "vulkan") };
    }
    // Qt Wayland warns on every focus move between the window and the HDR surface's: noise, not a fault.
    if std::env::var_os("QT_LOGGING_RULES").is_none() {
        // SAFETY: before Qt or any other thread starts.
        unsafe { std::env::set_var("QT_LOGGING_RULES", "qt.qpa.wayland.textinput=false") };
    }
    if cfg!(windows) && app::handed_over() {
        return;
    }
    i18n::bind(&i18n::locale_dir());
    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        // Where QML's own settings (panel sizes) live: ~/.config/rawvibes/rawvibes-qt.conf and the platform equivalents.
        app.as_mut().set_organization_name(&QString::from("rawvibes"));
        app.as_mut().set_organization_domain(&QString::from("io.github.rawvibes"));
        app.as_mut().set_application_name(&QString::from("rawvibes-qt"));
    }
    QQuickStyle::set_style(&QString::from("Basic"));
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        bridge::rv_install_images(engine.as_mut());
        // A QML error leaves no window: quit with an error (queued, so once exec runs) rather than run on invisibly.
        engine
            .as_mut()
            .on_object_creation_failed(|engine, _| Upcast::<QQmlEngine>::upcast_pin(engine).exit(1))
            .release();
        engine.load(&QUrl::from("qrc:/qt/qml/RawVibes/qml/Main.qml"));
    }
    let code = app.as_mut().map_or(1, |app| app.exec());
    // The engine (and the backend it owns) goes before the application, as Qt wants; then the exit code is passed on.
    drop(engine);
    drop(app);
    std::process::exit(code);
}
