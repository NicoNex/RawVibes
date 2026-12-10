#!/bin/sh
# Xcode build phase: the Rust editor (ffi crate) as a static library for the platform being built
# ($RUST_TARGET, from project.yml), optimised for a Release build, then the data it reads into the bundle (make share-into).
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
# Homebrew's Rust has only the Mac's standard library; rustup (brew install rustup) brings iPadOS's.
if [ "$PLATFORM_NAME" != macosx ] && [ -x /opt/homebrew/opt/rustup/bin/cargo ]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH" RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
fi
cd "$SRCROOT/.."
# Xcode's SDK and architectures are the app's: cargo's build scripts also compile for the host, which they would confuse.
env -u SDKROOT -u ARCHS \
  cargo build -p rawvibes-ffi --target "$RUST_TARGET" $([ "$CONFIGURATION" = Release ] && echo --release)
make --no-print-directory share-into RES="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH" \
  FRAMEWORKS="$TARGET_BUILD_DIR/$FRAMEWORKS_FOLDER_PATH" MAC="$([ "$PLATFORM_NAME" = macosx ] && echo 1)"
