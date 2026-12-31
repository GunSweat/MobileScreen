plugins {
    id("com.android.application")
}

android {
    namespace = "dev.mobilescreen"
    compileSdk = 36
    defaultConfig {
        applicationId = "dev.mobilescreen"
        minSdk = 29
        targetSdk = 36
        versionCode = 2
        versionName = "1.0.0"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(project(":pmb"))
}
