import hushpen.AndroidVersion

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

val coreOutput = providers.environmentVariable("HUSHPEN_MOBILE_CORE")
    .orElse(providers.environmentVariable("CARGO_TARGET_DIR").map { "$it/mobile" })
    .orElse("/Volumes/External1TB/data/_custom/droid/hushpen/target/macos-arm64/mobile")
val signingPath = providers.environmentVariable("HUSHPEN_ANDROID_KEYSTORE")
val bundledLicenses = tasks.register<Copy>("bundleLicenses") {
    from(rootProject.file("../../assets/THIRD-PARTY-NOTICES.html"))
    from(rootProject.file("../../LICENSE"))
    into(layout.buildDirectory.dir("generated/licenses"))
}
val appVersion: AndroidVersion = AndroidVersion.resolve(providers.environmentVariable("HUSHPEN_BUILD_VERSION").orNull) {
    providers.fileContents(rootProject.layout.projectDirectory.file("../../Cargo.toml")).asText.get()
}
tasks.register("writeVersionCode") {
    val code = appVersion.code
    val output = layout.buildDirectory.file("outputs/version-code.txt")
    inputs.property("code", code)
    outputs.file(output)
    doLast { output.get().asFile.writeText("$code\n") }
}

android {
    namespace = "com.mandalsuraj.hushpen"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.mandalsuraj.hushpen"
        minSdk = 29
        targetSdk = 36
        versionCode = appVersion.code
        versionName = appVersion.name
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
        // Without a key the keyboard has no GIF search. The key goes into every APK, so it is no secret, but it is not ours to publish here.
        buildConfigField("String", "KLIPY_KEY", "\"${providers.environmentVariable("HUSHPEN_KLIPY_KEY").getOrElse("")}\"")
    }
    signingConfigs {
        getByName("debug") {
            // A new machine has no such key. Android then makes its own.
            val key = rootProject.layout.buildDirectory.file("signing/debug.keystore").get().asFile
            if (key.exists()) storeFile = key
        }
        if (signingPath.isPresent) {
            create("release") {
                storeFile = file(signingPath.get())
                storePassword = providers.environmentVariable("HUSHPEN_ANDROID_STORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("HUSHPEN_ANDROID_KEY_ALIAS").orElse("hushpen").get()
                keyPassword = providers.environmentVariable("HUSHPEN_ANDROID_KEY_PASSWORD").get()
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "native_bindings.pro")
            if (signingPath.isPresent) signingConfig = signingConfigs.getByName("release")
        }
    }
    sourceSets.getByName("androidTest").assets.srcDir(rootProject.file("../../crates/hushpen-engine/tests/fixtures"))
    sourceSets.getByName("main") {
        java.srcDir("${coreOutput.get()}/bindings/kotlin")
        jniLibs.srcDir("${coreOutput.get()}/android/jniLibs")
        assets.srcDir(bundledLicenses.map { it.destinationDir })
    }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { resources.excludes += listOf("META-INF/AL2.0", "META-INF/LGPL2.1") }
    testOptions {
        unitTests.isReturnDefaultValues = true
        // The screens are laid out and drawn on the build machine (ScreensTest).
        unitTests.isIncludeAndroidResources = true
        unitTests.all {
            it.maxHeapSize = "3g"
            it.systemProperty("hushpen.screens", layout.buildDirectory.dir("outputs/screens").get().asFile.path)
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

tasks.configureEach {
    if ((name.startsWith("merge") && name.endsWith("Assets")) || name.contains("lint", ignoreCase = true)) dependsOn(bundledLicenses)
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.ui)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.navigation.compose)
    implementation(libs.androidx.core)
    implementation(libs.androidx.profileinstaller)
    implementation(libs.coroutines.android)
    implementation(libs.jna) { artifact { type = "aar"; extension = "aar" } }
    implementation(libs.mlkit.prompt)
    implementation(libs.mlkit.scanner)
    testImplementation(libs.junit)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.robolectric)
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.rules)
    androidTestImplementation(libs.androidx.test.junit)
    androidTestImplementation(libs.espresso.core)
    debugImplementation(libs.compose.ui.test.manifest)
    debugImplementation(libs.leakcanary)
}
