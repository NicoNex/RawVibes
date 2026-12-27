# Called from Rust by name (android/rust/src/lib.rs).
-keep class com.niconex.rawvibes.Native { *; }
-keep class com.niconex.rawvibes.Native$Sink { *; }
-keep class * implements com.niconex.rawvibes.Native$Sink { *; }
