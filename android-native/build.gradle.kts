import java.io.File
import java.util.Properties

plugins {
    id("com.android.application") version "9.1.0"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

// Every ABI the shipping APK supports. armv7 needs its 4 KB page size,
// the 64-bit targets the 16 KB flag set in the task below.
val androidAbis = linkedMapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "armeabi-v7a" to "armv7-linux-androideabi",
    "x86_64" to "x86_64-linux-android",
)

// Release signing from keystore.properties (CI writes it from
// KEYSTORE_BASE64/KEYSTORE_PASSWORD, alias glacier-eq).
// Absent locally, release builds stay unsigned for development.
val keystoreProperties = Properties().apply {
    val propFile = file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}
val hasReleaseKeystore = listOf("keyAlias", "keyPassword", "storeFile", "storePassword")
    .all { keystoreProperties.getProperty(it) != null }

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
        val clang = "$root/toolchains/llvm/prebuilt/$host-x86_64/bin"
        // 16 KB page size for the 64-bit ABIs (Play requirement), armv7 is 4 KB.
        environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS", "-C link-arg=-Wl,-z,max-page-size=16384")
        environment("CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS", "-C link-arg=-Wl,-z,max-page-size=16384")
        environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", "$clang/aarch64-linux-android26-clang")
        environment("CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER", "$clang/armv7a-linux-androideabi26-clang")
        environment("CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER", "$clang/x86_64-linux-android26-clang")
    }
    commandLine(
        "bash", "-c",
        androidAbis.values.joinToString(" && ") {
            "cargo build --locked --release --target $it --target-dir target"
        },
    )
}

val packageBridge = tasks.register("packageBridge") {
    dependsOn(cargoAndroid)
    val output = layout.buildDirectory.dir("generated/jniLibs")
    doLast {
        val root = output.get().asFile
        androidAbis.forEach { (abi, target) ->
            val destination = File(root, abi).apply { mkdirs() }
            File(projectDir, "bridge/target/$target/release/libglacier_android.so")
                .copyTo(File(destination, "libglacier_android.so"), overwrite = true)
        }
    }
}

val hostBridge = tasks.register<Exec>("hostBridge") {
    workingDir("bridge")
    commandLine("cargo", "build", "--locked", "--target-dir", "target")
}

tasks.withType<Test>().configureEach {
    dependsOn(hostBridge)
    inputs.files(fileTree("bridge/target/debug") { include("libglacier_android.*") })
    systemProperty("java.library.path", file("bridge/target/debug").absolutePath)
    // A JVM loads the bridge into one classloader only; Robolectric adds its own.
    setForkEvery(1)
}

android {
    namespace = "com.bukutsu.glaciereq.dev"
    compileSdk = 36

    defaultConfig {
        // Release builds keep the previous Android release's id so they install over
        // it in place (same signing key required) and can read its data for the
        // one-time migration. Debug builds add ".dev" and coexist with both.
        applicationId = "com.bukutsu.glaciereq"
        manifestPlaceholders["appLabel"] = "GEQ"
        minSdk = 26
        targetSdk = 36
        ndk.abiFilters += androidAbis.keys
        // Must stay above the shipping APK's versionCode for an in-place upgrade.
        versionCode = 200101
        versionName = "0.22.0"
    }

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
                storeFile = file(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("storePassword")
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".dev"
            versionNameSuffix = "-dev"
            manifestPlaceholders["appLabel"] = "Glacier EQ Dev"
        }
        release {
            if (hasReleaseKeystore) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }

    sourceSets["main"].apply {
        jniLibs.directories.add("build/generated/jniLibs")
        // Target curves are shared with the GPUI app (repo-root data/).
        assets.directories.add("../data")
        // So are the font and the Phosphor icons.
        assets.directories.add("../src-gpui/assets")
    }
    // The desktop's fallback font; Android has its own.
    androidResources.ignoreAssetsPatterns.add("DejaVuSans.ttf")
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
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.16.1")
    testImplementation("androidx.compose.ui:ui-test-junit4")
}
