package isomr;

public final class Probe {
    private static final Probe INSTANCE = new Probe();
    private int voidCalls;

    // Actual independent desktop application fields; never Android modeled
    // metadata. All eight primitive widths and a typed reference, instance
    // and static, with an immutable and a private control.
    public boolean fieldZ;
    public byte fieldB;
    public char fieldC;
    public short fieldS;
    public int fieldI;
    public long fieldJ;
    public float fieldF;
    public double fieldD;
    public Probe fieldL;
    public static boolean staticZ;
    public static byte staticB;
    public static char staticC;
    public static short staticS;
    public static int staticI;
    public static long staticJ;
    public static float staticF;
    public static double staticD;
    public static Probe staticL;
    public static final int FIELD_FINAL = 91;

    public Probe fieldState() {
        return fieldZ && fieldB == -91 && fieldC == 0xfabc &&
            fieldS == -12345 && fieldI == -123456789 &&
            fieldJ == 0x0123456789abcdefL &&
            Float.floatToRawIntBits(fieldF) == 0x80000000 &&
            Double.doubleToRawLongBits(fieldD) == 0xc029800000000000L &&
            fieldL == this && staticZ && staticB == -17 &&
            staticC == 0xd800 && staticS == -30001 && staticI == 12345678 &&
            staticJ == -9876543210123L &&
            Float.floatToRawIntBits(staticF) == 0x3f812345 &&
            Double.doubleToRawLongBits(staticD) == 0x8000000000000000L &&
            staticL == this ? this : null;
    }

    public void resetFieldState() {
        fieldZ=false; fieldB=0; fieldC=0; fieldS=0; fieldI=0; fieldJ=0;
        fieldF=0; fieldD=0; fieldL=null;
        staticZ=false; staticB=0; staticC=0; staticS=0; staticI=0; staticJ=0;
        staticF=0; staticD=0; staticL=null;
    }

    private boolean typed;
    private Probe() {}
    private Probe(int code, float fraction, long wide, double real) {
        if (code == 42) throw new IllegalArgumentException("owned constructor fixture");
        typed = code == -7 && Float.floatToRawIntBits(fraction) == 0xc0500000 &&
                wide == 0x0102030405060708L && Double.doubleToRawLongBits(real) == 0x4023000000000000L;
    }

    public Probe constructedValues() {
        return typed ? this : null;
    }

    public static Probe probe() {
        return INSTANCE;
    }

    public Probe instanceProbe() {
        return this;
    }

    public void voidProbe() {
        ++voidCalls;
    }

    public Probe voidProbeResult() {
        return voidCalls == 1 ? this : null;
    }

    public static void staticVoidProbe() {
    }
}
