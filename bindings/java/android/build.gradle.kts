import java.time.LocalDate
import java.time.ZoneOffset

plugins {
    id("com.android.library") version "8.7.3"
}

val buildVersion = System.getenv("RUPDF_BUILD_VERSION")?.takeIf { it.isNotBlank() } ?: "0.1.0-beta.5"
val releaseDate = System.getenv("RUPDF_RELEASE_DATE")?.takeIf { it.isNotBlank() }
    ?: LocalDate.now(ZoneOffset.UTC).toString()

version = buildVersion

android {
    namespace = "org.rupdf.android"
    compileSdk = 35

    defaultConfig {
        minSdk = 24
        consumerProguardFiles("consumer-rules.pro")
        manifestPlaceholders["rupdfVersion"] = buildVersion
        manifestPlaceholders["rupdfReleaseDate"] = releaseDate
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64", "x86")
        }
    }

    sourceSets {
        getByName("main") {
            java.srcDirs("src/main/java", "../java")
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

tasks.withType<JavaCompile>().configureEach {
    exclude("**/*Test.java")
}
