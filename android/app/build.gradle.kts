import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// Not in git: see "The Android app" in README.md
val signing = Properties().apply {
    rootProject.file("keystore.properties").takeIf { it.exists() }?.inputStream()?.use(::load)
}

// The app has the version of the computer's: both are released together.
val appVersion = Regex("(?m)^version = \"([^\"]+)\"")
    .find(providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml")).asText.get())!!
    .groupValues[1]
val (major, minor, patch) = appVersion.substringBefore('-').split('.').map(String::toInt)

// The commit this is built from. The checkout may be another user's in CI, which git refuses else.
fun git(vararg args: String) = providers.exec {
    commandLine("git", "-c", "safe.directory=*", *args)
    environment("TZ", "UTC")
}.standardOutput.asText.get().trim()

android {
    namespace = "org.roste.roundtable"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "org.roste.roundtable"
        minSdk = 30
        targetSdk = 37
        versionCode = major * 10000 + minor * 100 + patch
        versionName = appVersion
        buildConfigField("String", "COMMIT", "\"${git("rev-parse", "--short", "HEAD")}\"")
        // As GitHub writes the time of a release's commit: what tells development builds apart.
        val committed = git("log", "-1", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ")
        buildConfigField("String", "COMMITTED", "\"$committed\"")
    }

    signingConfigs {
        if (signing.isNotEmpty()) {
            create("release") {
                storeFile = rootProject.file(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            // Installs next to the release build
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.findByName("release")
        }
    }

    // The icons a seat may have are the window's own files
    sourceSets.named("main") { assets.directories.add("../../tauri/ui/icons") }
    androidResources { ignoreAssetsPatterns += "index.js" }

    buildFeatures {
        buildConfig = true
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        warningsAsErrors = true
        // New versions of the tools and libraries are looked at by hand, not by a failing build.
        disable += listOf("AndroidGradlePluginVersion", "GradleDependency", "NewerVersionAvailable")
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.activity.compose)
    implementation(libs.commonmark)
    implementation(libs.commonmark.tables)
    implementation(libs.compose.material3)
    implementation(libs.core)
    implementation(libs.coroutines)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.okhttp)

    testImplementation(libs.json) // Android's own org.json is a stub in unit tests
    testImplementation(libs.junit)
    testImplementation(libs.okhttp.mockwebserver)
    testImplementation(libs.okhttp.tls)
}
