# JNA's Android rules. The desktop window helpers refer to AWT, which Android lacks.
# https://github.com/java-native-access/jna/blob/5.18.1/www/FrequentlyAskedQuestions.md#jna-on-android
-dontwarn java.awt.*
-keep class com.sun.jna.* { *; }
-keep class * extends com.sun.jna.* { *; }
-keepclassmembers class * extends com.sun.jna.* { public *; }

# Generated UniFFI symbols, structure fields and callbacks are resolved by name.
-keep class com.mandalsuraj.hushpen.core.** { *; }
