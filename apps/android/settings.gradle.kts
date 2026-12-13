pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // The Rust core's certificate verifier's Kotlin side, which core/scripts/build.sh copies from its crate.
        maven {
            url = uri("app/build/rust/maven")
            content { includeGroup("rustls") }
        }
    }
}
rootProject.name = "Stickler"
include(":app")
