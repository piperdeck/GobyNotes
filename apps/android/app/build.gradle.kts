plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// versionName comes from the newest android/v* branch HEAD contains, as on the Mac (see specs/project.md, "Versions").
val sticklerVersion: String = runCatching {
    ProcessBuilder("git", "branch", "-a", "--merged", "HEAD", "--format=%(refname:short)", "--list", "android/v*", "*/android/v*")
        .directory(rootDir).start().inputStream.bufferedReader().readText().lines()
        .mapNotNull { Regex("""android/v([\d.]+)$""").find(it.trim())?.groupValues?.get(1) }
        .maxWithOrNull(compareBy({ it.split(".").map(String::toInt).let { v -> v.getOrElse(0) { 0 } * 1_000_000 + v.getOrElse(1) { 0 } * 1_000 + v.getOrElse(2) { 0 } } }))
}.getOrNull() ?: "0.0"

android {
    namespace = "app.stickler.android"
    compileSdk = 37

    defaultConfig {
        applicationId = "app.stickler.android"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = sticklerVersion
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildFeatures { compose = true }
    // automerge's jar carries native libraries for desktops (the unit tests use them); devices get androidnative's.
    packaging { resources.excludes += "native/**" }
    testOptions { unitTests.isReturnDefaultValues = true }
    // The shared format fixtures, for the instrumented editor tests.
    sourceSets["androidTest"].assets.directories += "../../../format/fixtures/notes"
    // The Rust core (core/, specs/initiatives/rust-core.md), built by buildRustCore below: its .so files and Kotlin bindings.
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
    implementation(libs.automerge)
    implementation(libs.automerge.androidnative)
    implementation(libs.jna) { artifact { type = "aar" } }
    implementation(libs.rustls.verifier)
    implementation(libs.work)
    testImplementation(libs.jna)
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
}
