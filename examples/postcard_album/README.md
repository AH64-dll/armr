# Postcard Album
An original ARM64 Android NativeActivity, not a video or a pre-rendered desktop mockup. It opens two JPEG assets inside its own APK, checks the NDK decoder header, requests RGB565 and decodes straight into the locked native window at the returned pitch. One card is color, the other progressive grayscale. Tap anywhere to turn the page; otherwise the cards alternate every 1.45 seconds. The app has no networking, account, sound or external art.
 
In a Linux development package:
 
    ./Try-Local-APK.sh prepare examples/postcard_album/postcards.apk ./postcard-library
    ./Try-Local-APK.sh run --trusted-local-app ./postcard-library
 
Add --headless to the second command for a five-second software-Mesa check. The regular Windows handoff uses the same APK through its provided local-APK launcher after preparing the separately supplied original dependencies. Windows execution must be checked there. Build the APK locally with build.py --ndk <NDK r27d> --aapt2 <aapt2> --android-jar <framework/android.jar> --out postcards.apk. The two hand-designed images are committed; running make_art.py (Pillow) is optional.
