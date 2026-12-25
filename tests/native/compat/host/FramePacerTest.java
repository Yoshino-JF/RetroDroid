package local.retrodroid.host;

public final class FramePacerTest {
    static void check(boolean condition){
        if(!condition)throw new AssertionError("frame pacing");
    }
    public static void main(String[] args){
        for(int fps:new int[]{30,60}){
            long period=1_000_000_000L/fps;
            FramePacer pacer=new FramePacer(fps);
            check(pacer.delay(0)==0);
            check(pacer.delay(period/2)==period-period/2);
            check(pacer.delay(period+1000)==0);
            check(pacer.delay(period+2000)==period-2000);
            check(pacer.delay(period*20)==0);
            check(pacer.delay(period*20)==period);
            pacer.reset();
            check(pacer.delay(period*20)==0);
            pacer.reset();
            long start=Long.MAX_VALUE-1500;
            for(int i=0;i<fps*10;i++){
                long now=start+i*period;
                check(pacer.delay(now)==0);
                check(pacer.delay(now+1)==period-1);
            }
        }
        FramePacer auto=new FramePacer(0);
        check(auto.delay(0)==0 && auto.delay(1)==1_000_000_000L/30-1);
        check(auto.target(20)==20 && auto.delay(1)==49_999_999L);
        check(auto.target(0)==0 && auto.target(-1)==0 && auto.target(1001)==0);
        check(auto.delay(49_999_999L)==1 && auto.delay(50_000_000L)==0);
        check(auto.target(1000)==60 && auto.delay(50_000_001L)==1_000_000_000L/60-1);
        check(auto.target(30)==30 && auto.target(30)==0);
        check(new FramePacer(60).target(20)==0 && new FramePacer(30).target(1000)==0);
        try{new FramePacer(-1);throw new AssertionError("accepted retired mode");}
        catch(IllegalArgumentException expected){}
        try{new FramePacer(1);throw new AssertionError("accepted invalid fps");}
        catch(IllegalArgumentException expected){}
        System.out.println("PASS 30/60 pacing, early wake, late frame, pause, clock wrap, invalid rate");
    }
}
