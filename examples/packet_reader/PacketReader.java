final class PacketReader {
    static native int check();
    public static void main(String[] args) {
        System.load(new java.io.File(args[0]).getAbsolutePath());
        int rc=check();if(rc!=0)throw new AssertionError("JNI check "+rc);
        System.out.println("Packet Reader: shared native packet, two decoded colors, read-only exceptions and compaction passed");
    }
}
