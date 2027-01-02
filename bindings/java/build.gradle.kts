import java.time.LocalDate
import java.time.ZoneOffset
import org.gradle.jvm.tasks.Jar

plugins {
    `java-library`
}

val buildVersion = System.getenv("RUPDF_BUILD_VERSION")?.takeIf { it.isNotBlank() }
    ?: findProperty("rupdfVersion")?.toString()?.takeIf { it.isNotBlank() }
    ?: "0.1.0-beta.6"
val releaseDate = System.getenv("RUPDF_RELEASE_DATE")?.takeIf { it.isNotBlank() }
    ?: LocalDate.now(ZoneOffset.UTC).toString()

group = "org.rupdf"
version = buildVersion

java {
    toolchain {
        languageVersion.set(JavaLanguageVersion.of(17))
    }
    withSourcesJar()
    withJavadocJar()
}

sourceSets {
    main {
        java.setSrcDirs(listOf("java"))
        java.exclude("**/*Test.java")
    }
    test {
        java.setSrcDirs(listOf("java"))
        java.include("**/*Test.java")
    }
}

repositories {
    mavenCentral()
}

dependencies {
    testImplementation("org.junit.jupiter:junit-jupiter:5.11.4")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.named<Jar>("jar") {
    manifest {
        attributes(
            "Implementation-Title" to "RuPDF Java Bindings",
            "Implementation-Version" to project.version.toString(),
            "Implementation-Vendor" to "RuPDF Contributors",
            "Build-Date" to releaseDate,
        )
    }
}

tasks.named<Jar>("sourcesJar") {
    exclude("META-INF/native/**")
    manifest {
        attributes(
            "Implementation-Title" to "RuPDF Java Bindings Sources",
            "Implementation-Version" to project.version.toString(),
            "Build-Date" to releaseDate,
        )
    }
}

tasks.test {
    useJUnitPlatform()
    systemProperty(
        "rupdf.library.path",
        System.getProperty("rupdf.library.path", "")
    )
}
