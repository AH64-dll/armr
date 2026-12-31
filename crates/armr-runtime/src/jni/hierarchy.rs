//! Explicit compatibility metadata. Unknown Android/app classes require a VM
//! or class-file metadata; never invent an immediate parent or a negative cast.
use super::reference::normalize;
use std::collections::HashSet;

const OBJECT: &str = "java/lang/Object";
const SERIAL: &str = "java/io/Serializable";
const CLONE: &str = "java/lang/Cloneable";
#[derive(Clone, Copy)]
enum Kind {
    Root,
    Interface,
    Child(&'static str),
}
fn kind(n: &str) -> Option<Kind> {
    use Kind::*;
    Some(match n {
        "java/lang/Object" => Root,
        "java/lang/Cloneable"
        | "java/io/Serializable"
        | "java/lang/CharSequence"
        | "java/lang/Comparable"
        | "java/lang/Appendable"
        | "java/lang/Runnable"
        | "java/lang/AutoCloseable"
        | "java/io/Closeable"
        | "java/lang/Iterable"
        | "java/util/Collection"
        | "java/util/List"
        | "java/util/Set"
        | "java/util/Map"
        | "android/os/Parcelable"
        | "android/os/Handler$Callback"
        | "android/view/Choreographer$FrameCallback"
        | "android/hardware/display/DisplayManager$DisplayListener"
        | "com/google/android/ump/ConsentInformation$OnConsentInfoUpdateSuccessListener"
        | "com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener" => {
            Interface
        }
        "java/lang/Class"
        | "java/lang/String"
        | "java/lang/ClassLoader"
        | "java/lang/Thread"
        | "java/lang/reflect/Method"
        | "java/lang/AbstractStringBuilder"
        | "java/lang/Number"
        | "java/lang/Boolean"
        | "java/lang/Character"
        | "java/lang/Throwable"
        | "java/io/File"
        | "java/io/FileDescriptor"
        | "java/io/InputStream"
        | "java/nio/Buffer"
        | "android/content/res/AssetFileDescriptor"
        | "android/content/res/Resources"
        | "android/content/res/Configuration"
        | "android/content/pm/PackageInfo"
        | "android/content/pm/PackageItemInfo"
        | "android/content/Context"
        | "android/content/BroadcastReceiver"
        | "android/content/IntentFilter"
        | "android/os/BaseBundle"
        | "android/view/InputEvent"
        | "android/view/View"
        | "android/content/Intent"
        | "android/media/PlayerBase"
        | "android/media/AudioAttributes"
        | "android/media/AudioAttributes$Builder"
        | "android/media/AudioFormat"
        | "android/media/AudioFormat$Builder"
        | "android/media/AudioTrack$Builder" => Child(OBJECT),
        "android/media/AudioTrack" | "android/media/MediaPlayer" => {
            Child("android/media/PlayerBase")
        }
        "java/lang/StringBuilder" | "java/lang/StringBuffer" => {
            Child("java/lang/AbstractStringBuilder")
        }
        "java/lang/Byte" | "java/lang/Short" | "java/lang/Integer" | "java/lang/Long"
        | "java/lang/Float" | "java/lang/Double" => Child("java/lang/Number"),
        "java/lang/Exception" | "java/lang/Error" => Child("java/lang/Throwable"),
        "java/lang/RuntimeException"
        | "java/io/IOException"
        | "java/lang/ClassNotFoundException" => Child("java/lang/Exception"),
        "java/lang/VirtualMachineError" => Child("java/lang/Error"),
        "java/lang/OutOfMemoryError" => Child("java/lang/VirtualMachineError"),
        "java/io/FileNotFoundException" => Child("java/io/IOException"),
        "java/lang/NumberFormatException" => Child("java/lang/IllegalArgumentException"),
        "java/lang/IndexOutOfBoundsException"
        | "java/lang/IllegalArgumentException"
        | "java/lang/IllegalStateException"
        | "java/lang/IllegalMonitorStateException"
        | "java/lang/NullPointerException"
        | "java/lang/UnsupportedOperationException"
        | "android/content/res/Resources$NotFoundException"
        | "java/lang/ArrayStoreException"
        | "java/lang/NegativeArraySizeException"
        | "java/nio/BufferOverflowException"
        | "java/nio/BufferUnderflowException" => Child("java/lang/RuntimeException"),
        "java/lang/ArrayIndexOutOfBoundsException"
        | "java/lang/StringIndexOutOfBoundsException" => {
            Child("java/lang/IndexOutOfBoundsException")
        }
        "java/nio/ReadOnlyBufferException" => Child("java/lang/UnsupportedOperationException"),
        "java/nio/InvalidMarkException" => Child("java/lang/IllegalStateException"),
        "java/nio/ByteBuffer" => Child("java/nio/Buffer"),
        "java/nio/MappedByteBuffer" => Child("java/nio/ByteBuffer"),
        "java/nio/DirectByteBuffer" => Child("java/nio/MappedByteBuffer"),
        "android/content/pm/ApplicationInfo" => Child("android/content/pm/PackageItemInfo"),
        "android/app/Activity" => Child("android/view/ContextThemeWrapper"),
        "android/app/NativeActivity" => Child("android/app/Activity"),
        // DeviceAdminReceiver is an actual BroadcastReceiver subclass; this
        // only validates Java reference type, never grants device-admin rights.
        "android/app/admin/DeviceAdminReceiver" => Child("android/content/BroadcastReceiver"),
        "android/app/Application" | "android/app/Service" => {
            Child("android/content/ContextWrapper")
        }
        "android/view/ContextThemeWrapper" => Child("android/content/ContextWrapper"),
        "android/content/ContextWrapper" => Child("android/content/Context"),
        "android/os/Bundle" | "android/os/PersistableBundle" => Child("android/os/BaseBundle"),
        "android/view/MotionEvent" | "android/view/KeyEvent" => Child("android/view/InputEvent"),
        a if a.starts_with('[') => Child(OBJECT),
        _ => return None,
    })
}
pub fn parent(n: &str) -> Option<Option<&'static str>> {
    Some(match kind(normalize(n))? {
        Kind::Child(parent) => Some(parent),
        _ => None,
    })
}
fn interfaces(n: &str) -> &'static [&'static str] {
    match n {
        "java/lang/String" => &[SERIAL, "java/lang/Comparable", "java/lang/CharSequence"],
        "java/lang/AbstractStringBuilder" => &["java/lang/Appendable", "java/lang/CharSequence"],
        "java/lang/StringBuilder" | "java/lang/StringBuffer" => &[SERIAL],
        "java/lang/Throwable" | "java/lang/Number" => &[SERIAL],
        "java/lang/Byte" | "java/lang/Short" | "java/lang/Integer" | "java/lang/Long"
        | "java/lang/Float" | "java/lang/Double" => &["java/lang/Comparable"],
        "java/lang/Boolean" | "java/lang/Character" | "java/io/File" => {
            &[SERIAL, "java/lang/Comparable"]
        }
        "java/lang/Class" => &[SERIAL],
        "java/lang/Thread" => &["java/lang/Runnable"],
        "android/content/res/AssetFileDescriptor" => {
            &["java/io/Closeable", "android/os/Parcelable"]
        }
        "java/io/InputStream" => &["java/io/Closeable"],
        "java/io/Closeable" => &["java/lang/AutoCloseable"],
        "java/util/List" | "java/util/Set" => &["java/util/Collection"],
        "java/util/Collection" => &["java/lang/Iterable"],
        "android/content/Intent"
        | "android/os/Bundle"
        | "android/os/PersistableBundle"
        | "android/view/InputEvent" => &["android/os/Parcelable"],
        _ => &[],
    }
}
fn primitive(s: &str) -> bool {
    matches!(
        s.as_bytes(),
        b"Z" | b"B" | b"C" | b"S" | b"I" | b"J" | b"F" | b"D"
    )
}
pub fn assignable(source: &str, target: &str) -> Option<bool> {
    let mut s = normalize(source);
    let mut t = normalize(target);
    loop {
        if s == t || t == OBJECT {
            return Some(true);
        }
        if !s.starts_with('[') || !t.starts_with('[') {
            break;
        }
        let (a, b) = (&s[1..], &t[1..]);
        if primitive(a) || primitive(b) {
            return Some(a == b);
        }
        s = normalize(a);
        t = normalize(b);
    }
    if s.starts_with('[') {
        return Some(t == CLONE || t == SERIAL);
    }
    if t.starts_with('[') {
        return Some(false);
    }
    let target_kind = kind(t)?;
    kind(s)?;
    let mut pending = vec![s];
    let mut seen = HashSet::new();
    while let Some(n) = pending.pop() {
        if n == t {
            return Some(true);
        }
        if !seen.insert(n) {
            continue;
        }
        if let Some(Some(p)) = parent(n) {
            pending.push(p);
        }
        pending.extend(interfaces(n).iter().copied());
    }
    // Interface edges intentionally enumerate just known positives. A missing
    // optional interface must not be presented as a verified negative cast.
    if matches!(target_kind, Kind::Interface) && s != OBJECT {
        None
    } else {
        Some(false)
    }
}
