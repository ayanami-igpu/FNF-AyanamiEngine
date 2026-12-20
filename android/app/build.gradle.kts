plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.ayanami.fnf"
    compileSdk = 34

    defaultConfig {
        applicationId = "io.github.ayanami.fnf"
        minSdk = 26 // Vulkan 1.0 and AAudio are available from API 26
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        release {
            // Sign with your own key for distribution. The debug key keeps
            // `assembleRelease` installable while testing.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    // The native libraries are produced by cargo-ndk into src/main/jniLibs.
    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")

    // Audio is already compressed; storing it as-is keeps APK reads fast and
    // avoids a second decompression pass.
    androidResources {
        noCompress += listOf("ogg", "mp3", "png", "json", "ttf")
    }
}
