# Keep JNI native methods and exception classes invoked from librupdf_java.
-keep class org.rupdf.NativeBridge {
    native <methods>;
}
-keep class org.rupdf.RuPdfException {
    public <init>(java.lang.String);
}
-keep class org.rupdf.TryLaterException {
    public <init>(java.lang.String);
}
