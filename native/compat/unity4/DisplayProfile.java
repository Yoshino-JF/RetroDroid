package local.retrodroid.host;

// Written as a single preference transaction, published as a single immutable value.
final class DisplayProfile {
    static final int[] AA={0,2,4,8}, AF={1,2,4,8}, FPS={60,90,120};
    final int msaa,af,rate;
    DisplayProfile(int a,int f,int hz) {
        msaa=choice(AA,a,4);
        af=choice(AF,f,8);
        rate=choice(FPS,hz,60);
    }
    private static int choice(int[] choices,int n,int fallback) {
        for(int v:choices) if(v==n) return n;
        return fallback;
    }
    int cap(float supported) {
        if (rate>=120 && supported>=119.5f) return 120;
        if (rate>=90 && supported>=89.5f) return 90;
        return 60;
    }
    static long period(int hz) {
        return Math.round(1_000_000_000.0/choice(FPS,hz,60));
    }
    // This is a view-level preference, not a measurement or a simulation clock.
    static final class ViewRate {
        interface Target {int request(int hz);}
        private final Target view;
        private int accepted;
        ViewRate(Target view) {this.view=view;}
        int vote() {return accepted;}
        void request(int hz) {
            if(view==null || hz==accepted) return;
            try {accepted=view.request(hz);}
            catch(RuntimeException | LinkageError unavailable) {accepted=-1;}
        }
    }
    // Owned by DTWindow. An unsupported or failed service never blocks game progress.
    static final class Hints {
        interface Session {
            void update(long budget);
            void report(long work);
            void close();
        }
        interface Factory { Session open(long budget); }
        private final Factory factory;
        private Session active;
        private String disabled;
        private boolean enabled;
        private int rate;
        Hints(Factory factory) {this.factory=factory;}
        String state() {
            return !enabled?"off":disabled!=null?disabled:active==null?"idle":"active";
        }
        void begin(boolean request,int fps) {
            enabled=request;
            if(!enabled) {pause();return;}
            if(disabled!=null || (active!=null && rate==fps)) return;
            try {
                if(active==null) active=factory.open(period(fps));
                else active.update(period(fps));
                if(active==null) disabled="unavailable";
                rate=fps;
            } catch(RuntimeException | LinkageError e) {fail();}
        }
        void finish(long ns,boolean presented) {
            if(active==null || !presented || ns<=0) return;
            try {active.report(ns);}
            catch(RuntimeException | LinkageError e) {fail();}
        }
        private void fail() {disabled="failed";pause();}
        void pause() {
            if(active==null) return;
            Session old=active;
            active=null;
            try {old.close();}
            catch(RuntimeException | LinkageError e) {disabled="failed";}
        }
    }
    static String actual(int state,int fps) {
        int aa=(state>>>4)&15,af=(state>>>8)&15;
        String value=(state&2)==0?"待进入场景":aa==0?"关闭":aa+"×";
        return "场景 MSAA "+value+"     AF "+(af<=1?"原版":af+"×")+"     帧率上限 "+fps;
    }
}
