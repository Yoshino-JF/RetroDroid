package local.retrodroid.host;

// The caller owns synchronization and drains pending touch releases before pause.
public final class HostState {
    public static boolean ready(boolean foreground,boolean attached,boolean stopped){
        return foreground && attached && !stopped;
    }
    private boolean hidden,held;
    public boolean paused(){return hidden || held;}
    public boolean background(boolean value){
        boolean before=paused();
        hidden=value;
        return before!=paused();
    }
    public boolean gamePause(boolean value){
        boolean before=paused();
        held=value;
        return before!=paused();
    }
}
