package local.retrodroid.host;

// One instance per cold diagnostic launch. A nativeSafePause from the
// Activity can precede or follow the focus-driven nativePause on GLThread.
public final class SurfacePausePairing {
    public static final int SAFE_PAUSE=15, PAUSE=16, RESUME=17;
    private boolean activityPaused, surfacePaused;

    public boolean before(int op) {
        return op==RESUME && activityPaused && !surfacePaused;
    }

    public void after(int op) {
        if(op==SAFE_PAUSE) activityPaused=true;
        if(op==PAUSE) surfacePaused=true;
        if(op==RESUME) activityPaused=surfacePaused=false;
    }
}
