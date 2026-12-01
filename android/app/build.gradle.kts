import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

// Version: bumped on every APK build (read by the Sefira release server), skip with -PnoBump.
val versionFile = rootProject.file("version.properties")
val versionProps = Properties().apply { if (versionFile.exists()) versionFile.inputStream().use { load(it) } }
var vCode = versionProps.getProperty("versionCode", "1").toInt()
var vPatch = versionProps.getProperty("versionPatch", "0").toInt()
val vMajor = versionProps.getProperty("versionMajor", "0").toInt()
val vMinor = versionProps.getProperty("versionMinor", "1").toInt()
val isApkBuild = gradle.startParameter.taskNames.any { it.lowercase().let { t -> "assemble" in t || "bundle" in t } }
if (isApkBuild && !project.hasProperty("noBump")) {
    vCode += 1; vPatch += 1
    versionProps.setProperty("versionCode", "$vCode"); versionProps.setProperty("versionPatch", "$vPatch")
    versionProps.setProperty("versionMajor", "$vMajor"); versionProps.setProperty("versionMinor", "$vMinor")
    versionFile.outputStream().use { versionProps.store(it, "Mudra version, auto-incremented on APK builds") }
}

// CI (release-apk.yml) passes VERSION_CODE / VERSION_NAME; local builds bump version.properties.
System.getenv("VERSION_CODE")?.toIntOrNull()?.let { vCode = it }

android {
    namespace = "dev.mudra.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "dev.mudra.app"
        minSdk = 26
        targetSdk = 35
        versionCode = vCode
        versionName = System.getenv("VERSION_NAME")?.takeIf { it.isNotBlank() } ?: "$vMajor.$vMinor.$vPatch"
    }

    // Release key: mudra-release.keystore + keystore.properties (both git-ignored). Falls back to debug signing.
    val keyProps = Properties().apply { rootProject.file("keystore.properties").takeIf { it.exists() }?.inputStream()?.use { load(it) } }
    signingConfigs {
        create("release") {
            val store = keyProps.getProperty("storeFile")?.let { rootProject.file(it) }
            if (store != null && store.exists()) {
                storeFile = store
                storePassword = keyProps.getProperty("storePassword")
                keyAlias = keyProps.getProperty("keyAlias")
                keyPassword = keyProps.getProperty("keyPassword")
            } else {
                initWith(getByName("debug"))
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.service)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.bundles.compose)
    implementation(libs.bundles.camerax)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.okhttp)
    implementation(libs.kotlinx.coroutines.android)
    debugImplementation(libs.compose.ui.tooling)
    testImplementation(libs.junit)
}
