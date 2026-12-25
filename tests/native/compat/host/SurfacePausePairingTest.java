package local.retrodroid.host;

// Standalone host check. This class is not included in the APK.
public final class SurfacePausePairingTest {
    private static void check(int expected, int... events) {
        SurfacePausePairing pairing=new SurfacePausePairing();
        int delivered=0;
        for(int op:events) {
            if(pairing.before(op)) {
                if(op!=SurfacePausePairing.RESUME) throw new AssertionError("Pause without resume");
                delivered++;
            }
            pairing.after(op);
        }
        if(delivered!=expected)
            throw new AssertionError(java.util.Arrays.toString(events)+" delivered="+delivered);
    }

    public static void main(String[] args) {
        check(0,11,12,17,13);
        check(0,15,11,12,13);
        check(1,15,11,12,13,17,13,17);
        check(0,15,11,12,16,17);
        check(0,16,15,11,12,17);
        check(0,16,17,16,17);
        check(1,15,15,17,17);
        check(2,15,17,16,15,17,15,17);
        System.out.println("PASS 8 surface pause sequences");
    }
}
