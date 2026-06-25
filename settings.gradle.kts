pluginManagement {
    repositories { google(); mavenCentral(); gradlePluginPortal() }
}
dependencyResolutionManagement {
    repositories { google(); mavenCentral() }
}
rootProject.name = "logpouch"
include(":logpouch-android")
project(":logpouch-android").projectDir = file("android")
