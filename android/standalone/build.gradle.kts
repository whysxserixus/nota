plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

abstract class EngineScript : DefaultTask() {
    @get:InputDirectory
    abstract val sources: DirectoryProperty

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    @TaskAction
    fun build() {
        val src = sources.get().asFile
        val inject = src.resolve("inject.js").readText()
            .replace("/*__NOTA_API__*/", src.resolve("engine_api.js").readText())
            .replace("__NOTA_HOST__", "music.youtube.com")
        val shim = """
            window.__TAURI_INTERNALS__ = {
              invoke: (command, payload) => {
                window.postMessage({ __notaOut: { command, payload: payload || {} } }, location.origin);
                return Promise.resolve();
              },
            };
        """.trimIndent()
        val dir = output.get().asFile.resolve("nota-ext").apply { mkdirs() }
        dir.resolve("engine.js").writeText(listOf(shim, inject, src.resolve("engine_offline.js").readText()).joinToString("\n"))
    }
}

val engineScript = tasks.register<EngineScript>("engineScript") {
    sources.set(rootProject.layout.projectDirectory.dir("../src"))
    output.set(layout.buildDirectory.dir("generated/engine"))
}

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(engineScript, EngineScript::output)
    }
}

android {
    namespace = "com.nota.mobile"
    compileSdk = 37
    compileSdkMinor = 2

    defaultConfig {
        applicationId = "com.nota.mobile"
        minSdk = 26
        targetSdk = 34
        versionCode = 600
        versionName = "0.6.0"
        // The commit in the Spotify trial log shows exactly which build was tested.
        val commit = runCatching { providers.exec { commandLine("git", "rev-parse", "--short", "HEAD") }.standardOutput.asText.get().trim() }.getOrDefault("")
        buildConfigField("String", "COMMIT", "\"$commit\"")
    }
    buildTypes {
        // The same key as in debug: an update installs on top, the data stays. Without debuggable, Android
        // compiles the app ahead of time.
        release {
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    lint {
        checkReleaseBuilds = false
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                it.systemProperty("robolectric.graphicsMode", "NATIVE")
                it.systemProperty("robolectric.pixelCopyRenderMode", "hardware")
                it.systemProperty("roborazzi.test.record", "true")
                it.maxHeapSize = "2g"
            }
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.media:media:1.7.0")
    // Emulator on the PC: -PnotaAbi=x86_64
    val abi = providers.gradleProperty("notaAbi").getOrElse("arm64-v8a")
    implementation("org.mozilla.geckoview:geckoview-$abi:161.0.20261118180411")

    val compose = platform("androidx.compose:compose-bom:2026.04.01")
    implementation(compose)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.3")
    implementation("androidx.lifecycle:lifecycle-process:2.8.3")
    implementation("io.coil-kt:coil-compose:2.6.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("io.github.takahirom.roborazzi:roborazzi:1.11.0")
    testImplementation("io.github.takahirom.roborazzi:roborazzi-compose:1.11.0")
    testImplementation(compose)
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
