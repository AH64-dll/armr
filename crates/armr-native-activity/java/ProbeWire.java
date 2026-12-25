package isomr;

import java.io.InputStream;
import java.io.OutputStream;

/** Original, private-pipe oracle. No reflection, command/class names, Android services, network or credentials. */
public final class ProbeWire {
    private static int value(Probe p, Probe singleton) {
        return p == null ? 2 : p == singleton ? 1 : 3;
    }
    public static void main(String[] args) throws Exception {
        if (args.length != 0) throw new IllegalArgumentException();
        final InputStream in = System.in;
        final OutputStream out = System.out;
        final Probe singleton = Probe.probe();
        if (singleton == null) return;
        out.write(0); out.write(0x57); out.flush();
        for (int turn=1; turn<=64; turn++) {
            int op=in.read(); if (op < 0) return;
            int seq=in.read(); if (seq != turn) return;
            int result;
            switch (op) {
                case 1: result=value(Probe.probe(),singleton); break;
                case 2: result=value(singleton.instanceProbe(),singleton); break;
                case 3: singleton.voidProbe(); result=0; break;
                case 4: result=value(singleton.voidProbeResult(),singleton); break;
                case 5: Probe.staticVoidProbe(); result=0; break;
                default: return;
            }
            out.write(seq);out.write(result);out.flush();
        }
    }
}
