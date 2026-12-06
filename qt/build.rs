use cxx_qt_build::{CxxQtBuilder, QResource, QResources, QmlFile, QmlModule};
use qt_build_utils::QResourceFile;

/// `qmake -query <var>`, with the qmake cxx-qt-build would find ($QMAKE, else qmake6, else qmake).
fn qmake(var: &str) -> String {
    let candidates = std::env::var("QMAKE").into_iter().chain(["qmake6".into(), "qmake".into()]);
    candidates
        .filter_map(|q| std::process::Command::new(q).args(["-query", var]).output().ok())
        .find(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .expect("qmake (Qt 6) on PATH or in $QMAKE")
}

fn main() {
    // The RHI (rhi/qrhi.h, for the HDR swapchain's info) is semi-public: in QtGui's versioned folder.
    let version = qmake("QT_VERSION");
    let rhi = [
        format!("{}/QtGui/{version}/QtGui", qmake("QT_INSTALL_HEADERS")),
        // macOS framework builds.
        format!("{}/QtGui.framework/Headers/{version}/QtGui", qmake("QT_INSTALL_LIBS")),
    ]
    .into_iter()
    .find(|d| std::path::Path::new(d).join("rhi/qrhi.h").exists())
    .expect("Qt's RHI headers (rhi/qrhi.h)");
    let qml = std::fs::read_dir("qml")
        .expect("qml/ exists")
        .map(|e| e.expect("readable qml/").file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".qml"))
        .map(|n| {
            let singleton = n == "Theme.qml" || n == "Store.qml";
            // "qml/X.qml", not Path::join: qmlcachegen puts the path in a C++ string, where Windows' '\' is an escape.
            QmlFile::from(format!("qml/{n}")).singleton(singleton)
        })
        .collect::<Vec<_>>();
    // Symbolic icons as resources: Windows and macOS have no icon theme to find them in.
    // RawVibes' own icons from data/icons, the theme's from icons/.
    let icons = ["icons", "../data/icons/hicolor/scalable/actions"]
        .iter()
        .flat_map(|d| {
            let names = std::fs::read_dir(d).unwrap_or_else(|e| panic!("{d}: {e}"));
            names.map(move |e| (d, e.expect("readable icon folder").file_name().to_string_lossy().into_owned()))
        })
        .filter(|(_, name)| name.ends_with(".svg"))
        .map(|(d, name)| QResourceFile::new(format!("{d}/{name}")).alias(format!("icons/{name}")))
        .collect::<Vec<_>>();
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=../data/icons");
    println!("cargo:rerun-if-changed=qml");
    println!("cargo:rerun-if-changed=cpp");
    let target = |k: &str| std::env::var(k).unwrap_or_default();
    const QT_MODULES: [&str; 3] = ["Gui", "Quick", "QuickControls2"];
    let mut builder = QT_MODULES
        .iter()
        .fold(CxxQtBuilder::new_qml_module(QmlModule::new("RawVibes").qml_files(qml)), |b, m| b.qt_module(m))
        .qrc_resources(QResources::new().resource(QResource::new().prefix("/").files(icons)))
        .include_dir("cpp")
        .include_dir(&rhi)
        .cpp_file("cpp/images.cpp")
        .cpp_file("cpp/hdrwindow.h")
        .files(["src/bridge.rs"]);
    if target("CARGO_CFG_TARGET_OS") == "macos" {
        builder = builder.cpp_file("cpp/titlebar_mac.mm");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    builder.build();
    // MinGW's ld reads libraries once, in order: Qt's import libraries come before the archive of our
    // C++ (RvHdrWindow's QQuickWindow symbols), so they are named again after it.
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "gnu" {
        for m in QT_MODULES.iter().rev().chain(&["Core"]) {
            println!("cargo:rustc-link-arg=-lQt6{m}");
        }
        // The exe's icon, through the windres that comes with MinGW's gcc.
        println!("cargo:rerun-if-changed=rawvibes.rc");
        println!("cargo:rerun-if-changed=../data/io.github.rawvibes.RawVibes.ico");
        let res = format!("{}/rawvibes-res.o", target("OUT_DIR"));
        let status = std::process::Command::new("windres").args(["rawvibes.rc", "-O", "coff", "-o", &res]).status();
        assert!(status.expect("windres on PATH").success(), "windres failed on rawvibes.rc");
        println!("cargo:rustc-link-arg-bins={res}");
    }
}
