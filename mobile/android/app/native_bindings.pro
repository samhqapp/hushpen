# JNA resolves the generated UniFFI symbols, structure fields and callbacks by name.
-keep class !com.sun.jna.Native,!com.sun.jna.Native$AWT,com.sun.jna.** { *; }
-keep class com.sun.jna.Native {
    <fields>;
    private !native <methods>;
}
-keepclassmembers,allowshrinking class com.sun.jna.Native { <methods>; }
-keep class com.mandalsuraj.hushpen.core.** { *; }
