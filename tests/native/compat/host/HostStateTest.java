package local.retrodroid.host;

public final class HostStateTest {
    static void check(boolean ok){if(!ok)throw new AssertionError();}
    public static void main(String[] args){
        for(int bits=0;bits<8;bits++)
            check(HostState.ready((bits&1)!=0,(bits&2)!=0,(bits&4)!=0)==(bits==3));
        HostState state=new HostState();
        check(!state.paused() && state.background(true));
        check(!state.background(true) && !state.gamePause(true));
        check(!state.background(false) && state.paused());
        check(state.gamePause(false) && !state.paused());
        check(state.gamePause(true) && !state.background(true));
        check(!state.gamePause(false) && state.background(false));
        check(FramePacer.nextDeadline(100,108,16,0)==116);
        check(FramePacer.nextDeadline(100,108,16,11)==119);
        check(FramePacer.nextDeadline(100,140,16,11)==156);
        check(FramePacer.nextDeadline(Long.MAX_VALUE-4,Long.MIN_VALUE,16,0)==Long.MIN_VALUE+11);
        check(DisplayLayout.fitAxis(1280,589,800,480)==982);
        check(DisplayLayout.fitAxis(589,1280,480,800)==589);
    }
}
