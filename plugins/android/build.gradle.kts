plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "app.fling.plugin"
    compileSdk = 34

    defaultConfig {
        minSdk = 26 // WifiNetworkSpecifier and LocalOnlyHotspot need 26+
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    // Supplied by the Tauri Android shell at build time.
    compileOnly("app.tauri:tauri-android:2.0.0")
}
