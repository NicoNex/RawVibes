// libaom and libjxl are C++: link the NDK's shared C++ runtime, which `cargo ndk --link-libcxx-shared` copies beside us.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-lib=c++_shared");
    }
}
