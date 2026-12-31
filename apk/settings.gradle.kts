pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "MobileScreen"
include(":app", ":pmb")
// The shared PC to phone library (git submodule).
project(":pmb").projectDir = file("../pmb/android")
