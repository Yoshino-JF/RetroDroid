package local.retrodroid.host;

public final class PerfProfileCheck {
    public static void main(String[] args) {
        WindowStats.Pacing timing=new WindowStats.Pacing();
        timing.context(42,true,0x842,42);
        timing.note(120,500000000L,500000000L,1000,20000000,19000000,1000000,1L,54);
        timing.attachKernels(3,2,12000);
        timing.attachCosts(11,123,9);
        timing.attachGc(0);
        WindowStats.Pacing copy=timing.snapshot();
        timing.context(43,true,0x842,43);
        timing.note(120,530000000L,530000000L,1000,30000000,29000000,1000000,1L,54);
        if(!copy.sessionReport().contains("skin=3 mix=2 kernelUs=12 audioWaitUs=11 drawUploadUs=123 checkpointUs=9") ||
            timing.sessionReport().contains("kernelUs=")) throw new AssertionError("stale spike");
        System.out.println("PASS per-spike costs and detached snapshots");
    }
}
