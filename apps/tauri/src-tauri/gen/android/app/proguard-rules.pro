# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile
# --- Fling: ML Kit barcode scanning + CameraX ---------------------------------
# The scanner is invoked through reflection/JNI and the barcode model is loaded
# by class name, so R8 must not rename or strip any of it. Without these rules a
# minified release APK crashes with NoClassDefFoundError when scanning starts.
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.internal.mlkit_vision_barcode.** { *; }
-keep class com.google.android.gms.internal.mlkit_common.** { *; }
-keep class com.google.mlkit.vision.barcode.** { *; }
-keep class com.google.mlkit.common.** { *; }
-dontwarn com.google.mlkit.**
-dontwarn com.google.android.gms.internal.mlkit_**

-keep class androidx.camera.** { *; }
-dontwarn androidx.camera.**

-keep class app.tauri.barcodescanner.** { *; }
-dontwarn app.tauri.barcodescanner.**

# Fling's own mobile plugin is loaded by class name from Rust and its
# @Command methods are discovered by reflection, so R8 must not rename or
# remove any of it.
-keep class app.fling.plugin.** { *; }
-keepclassmembers class app.fling.plugin.** {
    @app.tauri.annotation.Command <methods>;
}
-dontwarn app.fling.plugin.**

# Native methods and annotations used by Tauri/Wry.
-keepclasseswithmembernames class * { native <methods>; }
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod
