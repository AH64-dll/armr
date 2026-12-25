import isomr.Probe;
/** Runs only the existing source fixture on a desktop JVM. Not a guest run. */
public final class ProbeOracle {
    public static void main(String[] args) throws ReflectiveOperationException, InterruptedException {
        Probe p=Probe.probe();
        if(p==null || p.instanceProbe()!=p || p.voidProbeResult()!=null) throw new AssertionError("initial identity/state");
        p.voidProbe();
        if(p.voidProbeResult()!=p || Probe.probe()!=p) throw new AssertionError("post-call state");
        Probe.staticVoidProbe();
        try {Probe.class.getDeclaredMethod("missingProbe"); throw new AssertionError("missing method was found");}
        catch(NoSuchMethodException expected) {}
        final Probe[] observed=new Probe[1];
        Thread worker=new Thread(()->observed[0]=Probe.probe());worker.start();worker.join();
        if(observed[0]!=p) throw new AssertionError("static identity on worker");
        System.out.println("ARMR_PROBE_DESKTOP_JAVA_ORACLE pass");
    }
}
