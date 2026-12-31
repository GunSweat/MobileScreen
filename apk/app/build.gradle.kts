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
        versionCode = 1
        versionName = "0.1.0"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
