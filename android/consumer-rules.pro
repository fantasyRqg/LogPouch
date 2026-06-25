# Keep JNA + uniffi JNI entry points for R8/ProGuard consumers.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.logpouch_ffi.** { *; }
-keep class io.logpouch.** { *; }
