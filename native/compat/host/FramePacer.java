package local.retrodroid.host;

// A budget for real render calls. Never skip a guest frame or change its clock.
public final class FramePacer {
    private final boolean followGame;
    private long period;
    private boolean started;
    private long next;

    public FramePacer(int fps){
        if(fps!=0 && fps!=30 && fps!=60)throw new IllegalArgumentException("Unsupported frame limit");
        followGame=fps==0;
        period=1_000_000_000L/(followGame?30:fps);
    }
    public synchronized int target(int hint){
        if(!followGame || hint<10 || hint>1000)return 0;
        int fps=Math.min(60,hint);
        long updated=1_000_000_000L/fps;
        if(updated==period)return 0;
        if(started)next+=updated-period;
        period=updated;
        return fps;
    }
    public synchronized void reset(){started=false;}

    // Preserve the cadence for small wake-up delays, but do not issue a burst
    // of catch-up frames after loading or returning from the background.
    public synchronized long delay(long now){
        if(started && next-now>0)return next-now;
        if(!started || now-next>period/8)next=now;
        next+=period;
        started=true;
        return 0;
    }
    public synchronized void awaitFrame(){
        for(long wait;(wait=delay(System.nanoTime()))>0;){
            try {wait(wait/1_000_000L,(int)(wait%1_000_000L));}
            catch(InterruptedException e){Thread.currentThread().interrupt();return;}
        }
    }
}
