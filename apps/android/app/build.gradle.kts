plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// versionName comes from the newest android/v* branch HEAD contains, as on the Mac (see specs/project.md, "Versions").
val gobyVersion: String = runCatching {
    ProcessBuilder("git", "branch", "-a", "--merged", "HEAD", "--format=%(refname:short)", "--list", "android/v*", "*/android/v*")
        .directory(rootDir).start().inputStream.bufferedReader().readText().lines()
        .mapNotNull { Regex("""android/v([\d.]+)$""").find(it.trim())?.groupValues?.get(1) }
        .maxByOrNull(::versionNumber)
}.getOrNull() ?: "0.0"

// Each part as two digits, joined: 0.9.1 → 00 09 01 → 901. Play needs each upload's versionCode higher than the last.
fun versionNumber(version: String): Int {
    val parts = version.split(".").map(String::toInt)
    require(parts.size <= 3 && parts.all { it in 0..99 }) { "Version $version: up to 3 parts, each 0–99, for versionCode" }
    return parts.plus(listOf(0, 0, 0)).take(3).fold(0) { code, part -> code * 100 + part }
}
check(versionNumber("0.9") == 900 && versionNumber("0.9.1") == 901 && versionNumber("1.0") == 10000 && versionNumber("99.99.99") == 999999)

android {
    namespace = "app.gobynotes.android"
    compileSdk = 37

    defaultConfig {
        applicationId = "app.gobynotes.android"
        minSdk = 26
        targetSdk = 37
        versionCode = maxOf(1, versionNumber(gobyVersion))
        versionName = gobyVersion
        manifestPlaceholders["appLabel"] = "Goby"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // The Rust core is built for 64-bit only (specs/old/rust-core.md, decided 2026-12-13).
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    // The upload key, from ~/.gradle/gradle.properties (never the repository). Play re-signs with its own key.
    signingConfigs {
        create("upload") {
            storeFile = providers.gradleProperty("gobyUploadStore").orNull?.let(::file)
            storePassword = providers.gradleProperty("gobyUploadStorePassword").orNull
            keyAlias = "upload"
            keyPassword = providers.gradleProperty("gobyUploadKeyPassword").orNull
        }
    }
    buildTypes {
        release { signingConfig = signingConfigs.getByName("upload") }
        // Goby Testing: installs next to the Play copy (signed by Google, so nothing built here can replace it); notes are shared through sync.
        debug {
            applicationIdSuffix = ".debug"
            manifestPlaceholders["appLabel"] = "Goby Testing"
        }
    }

    buildFeatures { compose = true }
    testOptions { unitTests.isReturnDefaultValues = true }
    // The shared format fixtures, for the instrumented editor tests.
    sourceSets["androidTest"].assets.directories += "../../../format/fixtures/notes"
    // The Rust core (core/, specs/old/rust-core.md), built by buildRustCore below: its .so files and Kotlin bindings.
    sourceSets["main"].jniLibs.directories += "build/rust/jniLibs"
    sourceSets["main"].kotlin.directories += "build/rust/kotlin"
}

// Needs rustup's Android targets and cargo-ndk (core/README.md). Cargo builds only what changed.
val buildRustCore by tasks.registering(Exec::class) {
    commandLine(rootDir.resolve("../../core/scripts/build.sh").path, "android")
}
tasks.named("preBuild") { dependsOn(buildRustCore) }
// The unit tests run on this computer, so they load the core built for it.
tasks.withType<Test>().configureEach { systemProperty("jna.library.path", file("build/rust/host").path) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.datastore.preferences)
    implementation(libs.documentfile)
    implementation(libs.jna) { artifact { type = "aar" } }
    implementation(libs.rustls.verifier)
    implementation(libs.work)
    testImplementation(libs.jna)
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
}
