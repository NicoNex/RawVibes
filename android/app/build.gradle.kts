plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val abis = providers.gradleProperty("rawvibes.abis").get().split(',')

android {
    namespace = "com.niconex.rawvibes"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.niconex.rawvibes"
        minSdk = 28
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += abis }
    }

    // A release key from the environment (CI secrets: RAWVIBES_KEYSTORE is the keystore's path), else the debug key: an
    // APK installable either way, but only one signed with the same key installs over the last.
    val keystore = System.getenv("RAWVIBES_KEYSTORE")?.let(::file)?.takeIf { it.exists() }
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = keystore
            storePassword = System.getenv("RAWVIBES_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("RAWVIBES_KEY_ALIAS")
            keyPassword = System.getenv("RAWVIBES_KEY_PASSWORD")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
    buildFeatures { compose = true }
    // Compressed in the APK: a download a third smaller, unpacked once at install.
    packaging { jniLibs { useLegacyPackaging = true; excludes += "**/libonnxruntime4j_jni.so" } }
    // The models and the lens database are read as files: stored, not compressed, they unpack faster.
    androidResources { noCompress += listOf("bin", "json", "onnx", "mo") }
}

dependencies {
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("androidx.compose.material3:material3:1.5.0")
    implementation("androidx.compose.material:material-icons-extended:1.7.8")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.13.0")
    // The AI networks' runtime, which the Rust editor opens (core/src/segment.rs); its Java half is not used.
    implementation("com.microsoft.onnxruntime:onnxruntime-android:1.32.0")
    testImplementation("junit:junit:4.13.2")
}

// The Rust editor (android/rust) for each ABI into jniLibs, and the data it reads (models, lens database, translations)
// into the assets: `make share-android`. Debug builds use cargo's quick `fast` profile.
val repo = rootDir.parentFile
val ndk = androidComponents.sdkComponents.ndkDirectory.get().asFile
fun rustLibs(variant: String) = layout.buildDirectory.dir("rust/$variant").get().asFile
fun rust(variant: String) = tasks.register<Exec>("rust${variant.replaceFirstChar(Char::uppercase)}") {
    val out = rustLibs(variant)
    workingDir = repo
    // Only the ABIs asked for this time: one left from another build would ship too.
    doFirst { delete(out) }
    environment("ANDROID_NDK_HOME", ndk.path)
    environment("CMAKE_GENERATOR", "Ninja")
    environment("CMAKE_TOOLCHAIN_FILE", "$rootDir/cmake/ndk.cmake")
    commandLine(
        listOf("cargo", "ndk", "-P", "28", "--link-libcxx-shared", "-o", out.path) +
            abis.flatMap { listOf("-t", it) } +
            listOf("build", "-p", "rawvibes-android", "--profile", if (variant == "release") "release" else "fast"),
    )
}
val rustDebug = rust("debug")
val rustRelease = rust("release")
android.sourceSets.getByName("debug").jniLibs.directories.add(rustLibs("debug").path)
android.sourceSets.getByName("release").jniLibs.directories.add(rustLibs("release").path)
val shareData = tasks.register<Exec>("shareData") {
    workingDir = repo
    commandLine("make", "--no-print-directory", "share-into", "RES=$projectDir/src/main/assets", "COREML=")
}
tasks.configureEach {
    when (name) {
        "mergeDebugJniLibFolders" -> dependsOn(rustDebug)
        "mergeReleaseJniLibFolders" -> dependsOn(rustRelease)
        "mergeDebugAssets", "mergeReleaseAssets" -> dependsOn(shareData)
    }
}
