# Packet Reader

This original NDK NativeActivity draws two colors it decoded from one shared packet. It writes unsigned UTF-16, negative signed short and 32-bit words; hands a read-only view to a reader; verifies a duplicate and slice cannot write or compact; updates the packet through its writable alias; compacts an overlapping tail; and confirms that the existing view observes the same storage. The palette comes from two app-read words, not a host-rendered image. There is no media, network or account. The same C JNI code can be run on a stock desktop JVM independently.

Build locally with NDK r27d and official aapt2/Android framework resources:

    python3 build.py --ndk /path/to/android-ndk-r27d --aapt2 /path/to/aapt2 --framework /path/to/android.jar --out packet-reader.apk

Linux package, from its root:

    ./Try-Local-APK.sh prepare examples/packet_reader/packet-reader.apk ./packet-library owner
    ./Try-Local-APK.sh run --trusted-local-app ./packet-library --headless

Windows, after the standard dependency setup:

    .\Try-Local-APK.ps1 -Apk .\examples\packet_reader\packet-reader.apk -NewLibrary .\packet-library -Presentation owner
    .\Try-Local-APK.ps1 -Library .\packet-library -RunTrustedApp -Quick

Expected output: left amber RGB(225,158,66), right blue RGB(51,107,179), an error-free PacketReader log, and a normal timed close. The Windows instructions are provided for owner testing, not a claim that the cross-built program was Windows-tested. Only run trusted APKs.

Optional independent Linux JDK 21 JNI oracle, from the source directory with a complete JDK:

    cc -std=c11 -O2 -shared -fPIC -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" packet.c -o packet-jdk.so
    javac PacketReader.java
    java -Xcheck:jni PacketReader ./packet-jdk.so
