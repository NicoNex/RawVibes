# The NDK toolchain for the ABI cargo ndk is building: Rust build scripts (libaom, libjxl) run CMake without saying which.
set(ANDROID_ABI $ENV{ANDROID_ABI})
set(ANDROID_PLATFORM $ENV{ANDROID_PLATFORM})
include($ENV{CARGO_NDK_CMAKE_TOOLCHAIN_PATH})
