import java.io.File
import java.util.Properties

plugins {
    id("com.android.application") version "9.1.0"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

val cargoAndroid = tasks.register<Exec>("cargoAndroid") {
    workingDir("bridge")
    val ndk = providers.environmentVariable("ANDROID_NDK_HOME")
    doFirst {
        // Prefer ANDROID_NDK_HOME, then the NDK installed under the SDK
        // (sdk.dir from local.properties, else ANDROID_HOME).
        val fromEnv = ndk.orNull
        val localProps = Properties().apply {
            val file = File(rootDir, "local.properties")
            if (file.exists()) file.inputStream().use { load(it) }
        }
        val sdkDir = localProps.getProperty("sdk.dir")
            ?: providers.environmentVariable("ANDROID_HOME").orNull
            ?: error("Set ANDROID_NDK_HOME, or sdk.dir in local.properties, or ANDROID_HOME")
        val ndkDir = File(sdkDir, "ndk")
        val root = fromEnv ?: listOf("26.1.10909125")
            .map { File(ndkDir, it) }
            .firstOrNull { it.isDirectory }
            ?: ndkDir.listFiles()?.firstOrNull { it.isDirectory }?.absolutePath
            ?: error("No Android NDK under $ndkDir; install one with sdkmanager")
        val host = if (System.getProperty("os.name") == "Mac OS X") "darwin" else "linux"
        environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS", "-C link-arg=-Wl,-z,max-page-size=16384")
        environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
            "$root/toolchains/llvm/prebuilt/$host-x86_64/bin/aarch64-linux-android26-clang")
    }
    commandLine("cargo", "build", "--locked", "--release", "--target", "aarch64-linux-android",
        "--target-dir", "target")
}

val packageBridge = tasks.register<Sync>("packageBridge") {
    dependsOn(cargoAndroid)
    from("bridge/target/aarch64-linux-android/release/libglacier_android.so")
    into(layout.buildDirectory.dir("generated/jniLibs/arm64-v8a"))
}

val hostBridge = tasks.register<Exec>("hostBridge") {
    workingDir("bridge")
    commandLine("cargo", "build", "--locked", "--target-dir", "target")
}

tasks.withType<Test>().configureEach {
    dependsOn(hostBridge)
    inputs.files(fileTree("bridge/target/debug") { include("libglacier_android.*") })
    systemProperty("java.library.path", file("bridge/target/debug").absolutePath)
}

android {
    namespace = "com.bukutsu.glaciereq.dev"
    compileSdk = 36

    defaultConfig {
        // Release builds keep the shipping Tauri app's id so they install over
        // it in place (same signing key required) and can read its data for the
        // one-time migration. Debug builds add ".dev" and coexist with both.
        applicationId = "com.bukutsu.glaciereq"
        minSdk = 26
        targetSdk = 36
        ndk.abiFilters += "arm64-v8a"
        // Must stay above the shipping APK's versionCode for an in-place upgrade.
        versionCode = 200100
        versionName = "0.21.0"
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".dev"
            versionNameSuffix = "-dev"
        }
    }

    sourceSets["main"].apply {
        kotlin.directories.add("../tauri-plugin-hid/android/src/main/java/transport")
        jniLibs.directories.add("build/generated/jniLibs")
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    testOptions.unitTests.isIncludeAndroidResources = true
}

tasks.named("preBuild") { dependsOn(packageBridge) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.02.00"))
    implementation("androidx.activity:activity-compose:1.12.3")
    implementation("androidx.lifecycle:lifecycle-viewmodel:2.10.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.animation:animation")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.compose.material:material-icons-extended")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.16.1")
    testImplementation("androidx.compose.ui:ui-test-junit4")
}
