# The NDK toolchain for one ABI: Rust build scripts (libaom, libjxl) run CMake without saying which.
set(ANDROID_ABI arm64-v8a)
set(ANDROID_PLATFORM 28)
include($ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake)
