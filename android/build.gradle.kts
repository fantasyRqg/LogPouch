plugins {
    id("com.android.library") version "8.5.0"
    kotlin("android") version "2.0.0"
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
                it.systemProperty("jna.library.path", "${rootDir}/target/aarch64-apple-darwin/release")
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
