# Called from Rust by name (android/rust/src/lib.rs).
-keep class io.github.rawvibes.Native { *; }
-keep class io.github.rawvibes.Native$Sink { *; }
-keep class * implements io.github.rawvibes.Native$Sink { *; }
