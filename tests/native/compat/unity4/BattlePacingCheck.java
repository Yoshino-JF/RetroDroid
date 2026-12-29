package local.retrodroid.host;

// Synthetic durations matching the counts, rates and maxima from 1.7.13.
// No per-frame timings or events were recorded. Vary the peak location.
final class BattlePacingCheck {
    static final int[] count={23,20,19,24,22,24,22,22,26};
    static final double[] fps={46,38.6,37.3,47.5,43.4,46.6,40.9,39.6,51.6};
    static final double[] peak={66.36,74.55,75.07,63.95,62.63,66.65,78.34,61.93,73.29};
    static void require(boolean ok,String msg){ if(!ok) throw new AssertionError(msg); }
    static WindowStats.Pacing warm(int hz) {
        WindowStats.Pacing p=new WindowStats.Pacing();
        for(int i=1;i<=12;i++) {
            p.context(i,false,0x842,i);
            p.note(hz,i*18_000_000L,i*18_000_000L,1000);
            p.end(hz,0,true);
        }
        return p;
    }
    static double model(int position) {
        WindowStats.Pacing p=warm(120);
        WindowStats stats=new WindowStats();
        long wall=0;
        double guest=0;
        int step=12;
        stats.clock(0,0);
        for(int i=0;i<count.length;i++) {
            double ordinary=(1000*count[i]/fps[i]-peak[i])/(count[i]-1);
            for(int j=0;j<count[i];j++) {
                long duration=Math.round((j==(count[i]-1)*position/4?peak[i]:ordinary)*1e6);
                wall+=duration;
                int extra=p.extra();
                require(extra>=0 && extra<=25_000_000,"unsafe delta");
                guest+=1000.0/120+extra/1e6;
                long ns=Math.round(guest*1e6);
                stats.clock(wall,ns,true,120,extra);
                p.context(++step,false,0x842,step);
                p.note(120,wall+216_000_000L,ns+216_000_000L,1000);
                p.end(120,duration-DisplayProfile.period(120),true);
            }
        }
        return guest*1e6/wall;
    }
    public static void main(String[] args) {
        double worst=1,best=0;
        for(int i=0;i<=4;i++) {
            double speed=model(i);
            worst=Math.min(worst,speed);
            best=Math.max(best,speed);
        }
        System.out.printf("Synthetic guest/host %.4f..%.4f over 202 frames, 5 peak placements%n",worst,best);
        require(worst>0.97 && best<=1.001,"lost time after repeated short hitches");
        for(int hz:DisplayProfile.FPS) {
            WindowStats.Pacing p=warm(hz);
            long period=DisplayProfile.period(hz);
            long shift=0;
            for(int i=0;i<18000;i++) {
                long paid=p.endWithLead(hz,-500_000,true,period+(i%50==0?500_000:0));
                require(paid>=0 && paid<=250_000 && p.extra()==0,"bounded host lead");
                shift+=paid;
            }
            require(shift==180_000_000L,"long-run excess must not disappear");
            require(p.endWithLead(hz,1_000_000,true,period+1_400_000)==0,"no new sleep on late step");
            require(p.endWithLead(hz,-1,true,0)==250_000,"carry into existing sleep");
            p.reset();
            for(int i=0;i<12;i++)require(p.endWithLead(hz,-1,true,0)==0,"reset lead");
            p=warm(hz);
            p.endWithLead(hz,75_000_000-period,true,0);
            require(p.endWithLead(hz,-1,true,period+4_000_000)==0,"prior deficit consumed first");
            p=warm(hz);
            p.endWithLead(hz,0,true,period+2_000_000);
            require(p.endWithLead(hz,-1,false,0)==0,"no carry across non-presentation");
            p=warm(hz);
            p.context(13,false,0x842,13);
            p.note(hz,291_000_000L,235_000_000L,1000,75_000_000L,20_000_000L,100_000L,0L,84);
            require(p.needsGc(),"missed idle spike");
            p.attachCosts(12,1300,5);
            p.attachGc(0);
            WindowStats.Pacing saved=p.snapshot();
            p.context(14,false,0x842,14);
            p.note(hz,375_000_000L,270_000_000L,1000,84_000_000L,21_000_000L,100_000L,0L,85);
            require(saved.sessionReport().contains("idle spike step=13 cap="+hz)
                    && saved.sessionReport().contains("audioWaitUs=12 drawUploadUs=1300 checkpointUs=5")
                    && !p.sessionReport().contains("audioWaitUs=12"),"idle snapshot or stale cost");
            p.end(hz,75_000_000-period,true,75_000_000L);
            p.end(hz,3_000_000L,true,0);
            require(p.extra()==3_000_000L,"guest work counted twice");
            p=warm(hz);
            p.end(hz,75_000_000-period,true);
            require(period+p.extra()==33_333_333,"bounded first step");
            p.end(hz,3_000_000L,true);
            require(p.extra()>=3_000_000 && p.extra()<=5_500_000,"bounded recovery");
            p.end(hz,0,false);
            require(p.extra()==0,"no presentation");
            p=warm(hz);
            p.end(hz,75_000_000-period,true);
            p.reset();
            require(p.extra()==0,"pause/rate change");
            p=warm(hz);
            p.end(hz,900_000_000,true);
            require(p.extra()==0,"load");
            for(int i=0;i<8;i++) {
                p.end(hz,4_000_000,true);
                require(p.extra()==0,"load warmup");
            }
            for(int scene:new int[]{0,0x843,0x842}) {
                p=warm(hz);
                p.context(13,false,scene,13);
                p.note(hz,300_000_000,300_000_000,scene==0x842?150:1000);
                p.end(hz,60_000_000L,true);
                require(p.extra()==0,"menu or deliberate slow motion");
            }
        }
        System.out.println("PASS scene pacing, idle input, load, reset, slow motion and caps");
    }
}
