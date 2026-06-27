import com.vanniktech.maven.publish.AndroidSingleVariantLibrary
import com.vanniktech.maven.publish.SonatypeHost

plugins {
    id("com.android.library") version "8.5.0"
    kotlin("android") version "2.0.0"
    id("com.vanniktech.maven.publish") version "0.30.0"
}

fun hostRustTriple(): String {
    val os = System.getProperty("os.name").lowercase()
    val arch = System.getProperty("os.arch").lowercase()
    val cpu = if (arch.contains("aarch64") || arch.contains("arm64")) "aarch64" else "x86_64"
    return when {
        os.contains("mac") || os.contains("darwin") -> "$cpu-apple-darwin"
        os.contains("linux") -> "$cpu-unknown-linux-gnu"
        os.contains("win") -> "$cpu-pc-windows-msvc"
        else -> "$cpu-apple-darwin"
    }
}

android {
    namespace = "io.logpouch"
    compileSdk = 34
    defaultConfig {
        minSdk = 23
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            isReturnDefaultValues = true
            all {
                // JNA loads the host dylib for host-JVM unit tests.
                it.systemProperty("jna.library.path", "${rootDir}/target/${hostRustTriple()}/release")
            }
        }
    }
}

kotlin { jvmToolchain(17) }

dependencies {
    implementation("net.java.dev.jna:jna:5.14.0@aar")
    // Plain JNA jar so the host-JVM (Robolectric) test has the desktop native dispatch.
    testImplementation("net.java.dev.jna:jna:5.14.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("androidx.test:core:1.6.1")
}

// Rebuild the host FFI dylib before Robolectric unit tests so they never run
// against a stale UniFFI binding.
val buildHostFfi by tasks.registering(Exec::class) {
    workingDir = rootDir
    commandLine("cargo", "build", "-p", "logpouch-ffi", "--release", "--target", hostRustTriple())
}
tasks.withType<Test>().configureEach { dependsOn(buildHostFfi) }

afterEvaluate {
    tasks.findByName("testDebugUnitTest")?.dependsOn(buildHostFfi)
}

mavenPublishing {
    // Publishes the release AAR plus sources + javadoc jars (both required by Central).
    configure(
        AndroidSingleVariantLibrary(
            variant = "release",
            sourcesJar = true,
            publishJavadocJar = true,
        ),
    )
    publishToMavenCentral(SonatypeHost.CENTRAL_PORTAL)
    // Central requires signed artifacts; sign only when a key is configured so
    // local verification (publishToMavenLocal) works without GPG set up.
    if (project.findProperty("signingInMemoryKey") != null ||
        project.findProperty("signing.keyId") != null
    ) {
        signAllPublications()
    }

    coordinates("io.github.fantasyrqg", "logpouch-android", "0.1.1")

    pom {
        name = "LogPouch for Android"
        description = "Production-safe logging and diagnostics SDK for Android and iOS, " +
            "with a shared Rust core that stores app-owned rotated log files, redacts " +
            "sensitive data by default, mirrors to Logcat/OSLog, and exports a one-call " +
            "support bundle."
        url = "https://github.com/fantasyRqg/LogPouch"
        licenses {
            license {
                name = "The Apache License, Version 2.0"
                url = "https://www.apache.org/licenses/LICENSE-2.0.txt"
            }
        }
        developers {
            developer {
                id = "breeze"
                name = "breeze"
                email = "ranqingguo318@gmail.com"
            }
        }
        scm {
            connection = "scm:git:git://github.com/fantasyRqg/LogPouch.git"
            developerConnection = "scm:git:ssh://git@github.com/fantasyRqg/LogPouch.git"
            url = "https://github.com/fantasyRqg/LogPouch"
        }
    }
}
