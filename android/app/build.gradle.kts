import java.util.Properties
import javax.inject.Inject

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

/** Builds `android/native`, the engine inside the app. Cargo itself knows what has changed. */
abstract class CargoNdk @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Input abstract val targets: ListProperty<String>
    @get:Input abstract val platform: Property<Int>
    @get:Internal abstract val repository: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val into: DirectoryProperty

    init {
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun build() {
        val out = into.get().asFile
        // Cargo NDK leaves what an earlier build put there for another target.
        out.deleteRecursively()
        exec.exec {
            workingDir = repository.get().asFile
            environment("ANDROID_NDK_HOME", ndk.get().asFile.path)
            commandLine(
                listOf("cargo", "ndk") + targets.get().flatMap { listOf("-t", it) } +
                    listOf("-P", "${platform.get()}", "-o", out.path) +
                    listOf("build", "--locked", "-p", "roundtable-android", "--profile", "android"),
            )
        }
    }
}

/** Puts one file among the app's assets, without the rest of its folder. */
abstract class AssetFile @Inject constructor(private val files: FileSystemOperations) : DefaultTask() {
    @get:InputFile @get:PathSensitive(PathSensitivity.NAME_ONLY) abstract val from: RegularFileProperty
    @get:OutputDirectory abstract val into: DirectoryProperty

    @TaskAction
    fun copy() {
        files.sync {
            from(this@AssetFile.from)
            into(this@AssetFile.into)
        }
    }
}

androidComponents.onVariants { variant ->
    val name = variant.name.replaceFirstChar(Char::uppercase)
    val task = tasks.register<CargoNdk>("cargoNdk$name") {
        // The other is for the emulator.
        targets = if (variant.buildType == "debug") listOf("arm64-v8a", "x86_64") else listOf("arm64-v8a")
        platform = variant.minSdk.apiLevel
        repository = rootProject.layout.projectDirectory.dir("..")
        ndk = androidComponents.sdkComponents.ndkDirectory
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoNdk::into)
    val changelog = tasks.register<AssetFile>("changelog$name") {
        from = rootProject.layout.projectDirectory.file("../CHANGELOG.md")
    }
    variant.sources.assets?.addGeneratedSourceDirectory(changelog, AssetFile::into)
}

android {
    namespace = "org.roste.roundtable"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    // Also in .gitlab-ci.yml.
    ndkVersion = "28.0.13004108"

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
    implementation(libs.unifiedpush)

    testImplementation(libs.json) // Android's own org.json is a stub in unit tests
    testImplementation(libs.junit)
    testImplementation(libs.okhttp.mockwebserver)
    testImplementation(libs.okhttp.tls)
}
