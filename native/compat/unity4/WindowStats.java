package local.retrodroid.host;

import java.util.Arrays;
import java.util.Locale;

// Successful EGL submissions, not compositor presents. No allocation per frame.
final class WindowStats {
    enum Phase { OPEN, HOLD, INPUT, DISPLAY, ADVANCE, REWARD, CLOCK, SWAP, STATS, PACE, CLOSE }

    // A closed set of codes. Never copy exception text, paths or stack traces to the log.
    private static String exitCode(Throwable e,boolean stopping) {
        if(e==null) return stopping?"stop":"ended";
        if(e instanceof java.io.IOException || e instanceof java.io.UncheckedIOException) return "save_io";
        if(e instanceof OutOfMemoryError) return "memory";
        if(e instanceof LinkageError) return "linkage";
        String msg=e.getMessage();
        if(msg==null) return "other";
        switch(msg) {
            case "render failed": return "native_step";
            case "invalid touch batch": return "step_rejected";
            case "触控队列溢出": return "touch_queue";
            case "guest clock before frame deadline": return "deadline";
            case "stalled or reversed clock": return "clock_order";
            case "guest clock unavailable": return "clock_unavailable";
            case "invalid elapsed time": return "elapsed";
            case "Display profile rejected": return "display_rejected";
            case "启动图提交失败":
            case "EGL 画面提交失败": return "egl_swap";
            case "failed to serialize preferences":
            case "invalid preferences revision": return "save_snapshot";
            case "session release failed": return "release";
            case "session initialization failed": return "init";
            default: return "other";
        }
    }
    static String nativeLine(int status) {
        String cause=switch(status) {
            case -3 -> "platform";
            case -4 -> "reachability";
            case -5 -> "jni";
            case -6 -> "tick_limit";
            case -7 -> "import_limit";
            case -8 -> "render_stop";
            case -9 -> "guest_clock";
            case -10 -> "www";
            case -11 -> "file";
            case -12 -> "render_call";
            case -13 -> "render_execution_limit";
            case -14 -> "render_cpu_exit";
            case -15 -> "render_guest_code";
            case -16 -> "render_deadlock";
            case -17 -> "render_audio_timeout";
            case -18 -> "render_mixer";
            case -19 -> "render_thread";
            default -> "unknown";
        };
        return "nativeCause="+cause+" status="+status+"\n";
    }
    static String exitLine(Phase phase,Throwable e,boolean stopping,int steps,int swaps,int events) {
        return "windowEnd="+exitCode(e,stopping)+" phase="+phase+" completed="+steps
            +" swaps="+swaps+" touchEvents="+events+" stopping="+stopping+"\n";
    }

    private final long[] intervals=new long[120],work=new long[120],swap=new long[120];
    private int cursor,size;
    private long previous;
    private boolean started;
    private int steps,slowest,over50;
    private long advanceTotal,advancePeak;
    private final long[] topNs=new long[5];
    private final int[] topStep=new int[5];
    private final long[] guestDeltas=new long[120],hostDeltas=new long[120];
    private final double[] nominalNs=new double[120];
    private int clockCount=-1,clockCursor,peakStep;
    private long prevHost,prevGuest,peakGuest,hostAtPeak;
    private double frameStartMs;
    private int stationary,firstStationary;
    private int holds;
    private long heldNs;

    // Input landmarks, not a claim that a level has finished loading.
    // Store the matching guest delta and batch size before either is lost.
    static final class Play {
        private static final class Peaks {
            final long[] host=new long[5],game=new long[5];
            final int[] index=new int[5],events=new int[5];
            int first,n,over;
            void add(int step,long ns,long delta,int count) {
                if (n++==0) first=step;
                if (ns>50_000_000L) over++;
                int pos=Math.min(n-1,host.length-1);
                if (n>host.length && ns<=host[pos]) return;
                while (pos>0 && host[pos-1]<ns) {
                    host[pos]=host[pos-1];
                    game[pos]=game[pos-1];
                    index[pos]=index[pos-1];
                    events[pos]=events[pos-1];
                    pos--;
                }
                host[pos]=ns;
                game[pos]=delta;
                index[pos]=step;
                events[pos]=count;
            }
            String report(String label) {
                StringBuilder b=new StringBuilder(label).append(" first=").append(first)
                        .append(" n=").append(n).append(" over50=").append(over).append(" topUs=");
                for (int i=0;i<Math.min(n,host.length);i++) {
                    if (i!=0) b.append(',');
                    b.append(index[i]).append(':').append(host[i]/1000L).append(':')
                            .append(game[i]/1000L).append(':').append(events[i]);
                }
                return b.append('\n').toString();
            }
        }
        private final Peaks input=new Peaks(),dual=new Peaks();
        private final Contacts contacts;
        Play() {this(false);}
        Play(boolean enabled) {contacts=enabled ? new Contacts() : null;}
        private static final class Contacts {
            final int[] held=new int[4];
            int mask,peak,firstThree,run,longest,slowThree;
            // Called only for successfully submitted steps. Count transient
            // overlap separately from fingers still down at render time.
            void note(int step,long ns,int[] batch) {
                if (batch!=null) for (int i=0;i<batch.length;i+=4) {
                    int bit=1<<batch[i];
                    if (batch[i+1]==0) {
                        mask|=bit;
                        peak=Math.max(peak,Integer.bitCount(mask));
                        if (mask==7 && firstThree==0) firstThree=step;
                    } else if (batch[i+1]==1) mask&=~bit;
                }
                int count=Integer.bitCount(mask);
                held[count]++;
                if (count==3) {
                    longest=Math.max(longest,++run);
                    if (ns>50_000_000L) slowThree++;
                } else run=0;
            }
            String report() {
                return "peak="+peak+" first3="+firstThree+" held0="+held[0]+" held1="+held[1]
                        +" held2="+held[2]+" held3="+held[3]+" run3="+longest
                        +" over50ms3="+slowThree+" end="+Integer.bitCount(mask)+"\n";
            }
        }
        String contactReport() {return contacts==null ? "" : contacts.report();}
        void note(int step,long ns,long delta,int[] batch) {
            if (contacts!=null) contacts.note(step,ns,batch);
            int count=batch==null ? 0 : batch.length/4;
            if (count>0 || input.n>0) input.add(step,ns,delta,count);
            // TouchBatch allocates the lowest free slot, so DOWN in a higher
            // slot implies simultaneous contacts, even within one drain.
            if (dual.n==0) {
                int i=0;
                while (i<count && (batch[i*4]==0 || batch[i*4+1]!=0)) i++;
                if (i==count) return;
            }
            dual.add(step,ns,delta,count);
        }
        String report() {
            return input.report("afterInput")+dual.report("afterDual");
        }
    }

    void resumed(long elapsed) {
        if (elapsed<0) throw new IllegalArgumentException("reversed hold clock");
        // Preserve guest recurrence. Only exclude the acknowledged suspension.
        prevHost+=elapsed;
        started=false; // no frame interval crossing the pause
        heldNs+=elapsed;
        holds++;
    }
    String holdReport() {
        return "恢复次数 "+holds+" · 暂停 "+heldNs/1_000_000L+" ms\n";
    }

    // Anchor after the splash, then sample every completed step, including
    // those without draws. Consecutive ready times include the previous
    // submission, sleep and input collection. Neither clock drives the other.
    void clock(long host,long guest) {
        clock(host,guest,false);
    }
    void clock(long host,long guest,boolean budget) {
        clock(host,guest,budget,60);
    }
    void clock(long host,long guest,boolean budget,int fps) {
        clock(host,guest,budget,fps,0);
    }
    void clock(long host,long guest,boolean budget,int fps,int extraNs) {
        if (extraNs<0 || extraNs>25_000_000) throw new IllegalArgumentException("invalid elapsed time");
        if (fps!=60 && fps!=90 && fps!=120) throw new IllegalArgumentException("invalid guest rate");
        if (guest<0) throw new IllegalArgumentException("invalid guest time");
        double start=guest/1e6;
        if (clockCount>=0) {
            long wall=host-prevHost,game=guest-prevGuest;
            if (wall<=0 || game<0 || (game==0 && !budget))
                throw new IllegalArgumentException("stalled or reversed clock");
            if (budget) {
                // Mirror the native f64 recurrence, including its rounding.
                // The two JNI timestamps can differ by 1 ns due to rounding.
                start=Math.max(prevGuest/1e6,frameStartMs+1000.0/fps+extraNs/1e6);
                if (guest<Math.round(start*1e6)-1) throw new IllegalArgumentException("guest clock before frame deadline");
                // A predicted start inside the rounding tolerance cannot be
                // later than the observed finish. Don't carry that error.
                start=Math.min(start,guest/1e6);
                if (game==0 && stationary++==0) firstStationary=clockCount+1;
            }
            hostDeltas[clockCursor]=wall;
            guestDeltas[clockCursor]=game;
            nominalNs[clockCursor]=1e9/fps+extraNs;
            clockCursor=(clockCursor+1)%guestDeltas.length;
            if (game>peakGuest) {
                peakGuest=game;
                hostAtPeak=wall;
                peakStep=clockCount+1;
            }
        }
        frameStartMs=start;
        clockCount++;
        prevHost=host;
        prevGuest=guest;
    }

    long guestWorkNs() {return Math.max(0,prevGuest-Math.round(frameStartMs*1e6));}

    // A single short stall must not reset eight subsequent scene frames.
    // Never replay frames, loading or suspended time.
    static final class Pacing {
        private int warm,extra;
        private long remainingNs,repaidNs;
        private long leadNs;
        private int shortStalls,sceneFrames;
        private long start,anchor;
        private int samples,rate,scale=-2,minimum=-2;
        private long correction;
        private int cursor,used;
        private long advanceNs,cpuNs,swapNs,peakNs;
        private int commits;
        private boolean cpuMissing;
        // Snapshot numbers only on the game thread. Format on exit.
        private static final int WIDTH=25;
        private int vote;
        private float appHz,modeHz,minHz,maxHz;
        void screenRates(int request,float app,float mode) {
            vote=request;
            appHz=app;
            modeHz=mode;
            if(app>0) {
                minHz=minHz==0?app:Math.min(minHz,app);
                maxHz=Math.max(maxHz,app);
            }
        }
        private static final String[] HINTS={"n/a","off","active","unavailable","failed","mixed"};
        private int hint,windowHint;
        void hintState(String state) {
            hint=switch(state) {
                case "off" -> 1;
                case "active" -> 2;
                case "unavailable" -> 3;
                case "failed" -> 4;
                default -> 0;
            };
            if(windowHint==0) windowHint=hint;
            else if(windowHint!=hint) windowHint=5;
        }
        private final double[][] recent=new double[10][WIDTH];
        // Three slow interactive windows per cap, independent of the rolling tail.
        private final double[][] slow=new double[9][WIDTH];
        // One maximum per short burst. A shot may land after the finger has lifted.
        // Reserve three slots for long frames without a recent touch.
        private final long[][] spikes=new long[12][21];
        private long[] pendingGc;
        void attachKernels(long skin,long mix,long ns) {
            if(pendingGc==null) return;
            pendingGc[15]=skin;
            pendingGc[16]=mix;
            pendingGc[17]=ns;
        }
        boolean needsGc() {return pendingGc!=null;}
        void attachCosts(long audioUs,long glUs,long saveUs) {
            if(pendingGc==null) return;
            pendingGc[18]=audioUs;
            pendingGc[19]=glUs;
            pendingGc[20]=saveUs;
        }
        void attachGc(long span) {
            if(pendingGc!=null) pendingGc[14]=span;
            pendingGc=null;
        }
        private long lastInput;
        private boolean peakChanged;
        private long snapshotAt;
        Pacing pollSnapshot(long now) {
            if(!peakChanged && snapshotAt!=0 && now-snapshotAt<500_000_000L) return null;
            peakChanged=false;
            snapshotAt=now;
            return snapshot();
        }
        private void peak(int fps,long now,long work,long cpu,long swap,long packed,int draws) {
            if(touched) lastInput=now;
            boolean idle=lastInput==0 || now-lastInput>3_000_000_000L;
            if(swap<0 || draws<=0 || (scene&3)!=2 || work+swap<=Math.round(1e9/fps)) return;
            if(idle && (sceneFrames<8 || scale!=1000 || work+swap<25_000_000L)) return;
            int base=idle?9:fps==60?0:fps==90?3:6, slot=base;
            for(int i=base;i<base+3;i++) {
                if(spikes[i][0]!=0 && now-spikes[i][0]<250_000_000L) {slot=i;break;}
                if(spikes[i][1]<spikes[slot][1]) slot=i;
            }
            long[] r=spikes[slot];
            if(work+swap<=r[1]) return;
            peakChanged=true;
            r[0]=now; r[1]=work+swap; r[2]=endStep; r[3]=fps; r[4]=work;
            r[5]=cpu; r[6]=swap; r[7]=packed; r[8]=draws; r[9]=scene;
            r[10]=hint;
            r[11]=vote; r[12]=Math.round(appHz*100); r[13]=Math.round(modeHz*100);
            r[14]=-1;
            r[15]=-1;
            r[16]=r[17]=0;
            r[18]=r[19]=r[20]=-1;
            pendingGc=r;
        }
        // Only the game thread reads mutable counters. The UI owns a detached report.
        Pacing snapshot() {
            if(used==0 && endStep==0) return null;
            Pacing p=new Pacing();
            p.used=used; p.cursor=cursor; p.endStep=endStep;
            p.shortStalls=shortStalls; p.repaidNs=repaidNs; p.remainingNs=remainingNs;
            for(int i=0;i<recent.length;i++) System.arraycopy(recent[i],0,p.recent[i],0,WIDTH);
            for(int i=0;i<slow.length;i++) {
                System.arraycopy(slow[i],0,p.slow[i],0,WIDTH);
            }
            for(int i=0;i<spikes.length;i++) System.arraycopy(spikes[i],0,p.spikes[i],0,spikes[i].length);
            return p;
        }
        private int endStep,scene,inputs,overBudget;
        private long textures=-1,textureStart=-1;
        private boolean touched;
        void context(int step,boolean input,int display,long updates) {
            endStep=step;
            touched=input;
            scene=display;
            textures=updates;
        }
        private static double cadence(double[] row) {
            return row[14]<0?row[1]:Math.min(row[1],row[14]);
        }
        private void keepSlow(double[] row) {
            if (inputs==0 || commits<8 || (scene&2)==0 || (scene&1)!=0) return;
            int base=rate==60?0:rate==90?3:6;
            int slot=base;
            for(int i=base;i<base+3;i++) {
                if(slow[i][0]==0) {slot=i;break;}
                if(cadence(slow[i])>cadence(slow[slot])) slot=i;
            }
            if(slow[slot][0]==0 || cadence(row)<cadence(slow[slot]))
                System.arraycopy(row,0,slow[slot],0,WIDTH);
        }
        private long entries,ticks,drawCount;
        private boolean missingWork;
        private void clearCosts() {
            minHz=maxHz=0;
            windowHint=0;
            inputs=overBudget=0;
            entries=ticks=drawCount=0;
            missingWork=false;
            advanceNs=cpuNs=swapNs=peakNs=0;
            commits=0;
            cpuMissing=false;
        }
        int extra() {return extra;}
        void reset() {
            warm=extra=samples=sceneFrames=0;
            leadNs=0;
            remainingNs=0;
            pendingGc=null;
            lastInput=0;
            clearCosts();
            correction=0;
            start=0;
            scale=minimum=-2;
        }
        void end(int fps,long late,boolean presented) {
            end(fps,late,presented,0);
        }
        // AVD experiment only. Guest work can extend past the next nominal
        // start. end() already offsets any earlier deficit with that work.
        // Carry the remainder into future host sleeps, never the game clock.
        long endWithLead(int fps,long late,boolean presented,long guestWork) {
            boolean eligible=warm>=8 && sceneFrames>=8 && (scene&3)==2 && scale==1000;
            long debt=remainingNs;
            end(fps,late,presented,guestWork);
            if(!eligible || !presented || warm<8 || guestWork>100_000_000L) {
                leadNs=0;
                return 0;
            }
            long span=Math.round(1e9/fps)+Math.max(0L,late);
            leadNs=Math.min(40_000_000L,leadNs+Math.max(0L,guestWork-span-debt));
            long cancel=Math.min(remainingNs,leadNs);
            remainingNs-=cancel;
            leadNs-=cancel;
            if(late>=0) return 0;
            long shift=Math.min(250_000L,leadNs);
            leadNs-=shift;
            return shift;
        }
        void end(int fps,long late,boolean presented,long guestWork) {
            extra=0;
            long period=Math.round(1e9/fps);
            boolean sceneActive=(scene&3)==2 && scale==1000 && presented;
            if(!sceneActive) {remainingNs=0;sceneFrames=0;}
            boolean eligible=sceneActive && sceneFrames>=8;
            if (!presented || late>100_000_000L-period || (!eligible && late>50_000_000L)) {
                warm=sceneFrames=0;
                remainingNs=0;
                return;
            }
            if(sceneActive && sceneFrames<8) sceneFrames++;
            if (warm<8) {warm++;return;}
            long limit=33_333_333L-period;
            long delay=Math.max(0L,late);
            extra=(int)Math.min(limit,delay);
            if(!eligible) return;
            if(late>50_000_000L) shortStalls++;
            // Native starts at max(previous finish, scheduled start).
            // Subtract time already advanced inside the guest, including audio.
            long span=period+delay;
            long covered=Math.max(guestWork,period+extra);
            if(covered>span) {
                remainingNs=Math.max(0,remainingNs-(covered-span));
                return;
            }
            long pay=Math.min(remainingNs,Math.min(2_500_000L,span/8));
            long applied=Math.min(limit-extra,pay);
            extra+=(int)applied;
            repaidNs+=applied;
            remainingNs=Math.min(40_000_000L,remainingNs-applied+span-covered);
        }
        void note(int fps,long wall,long guest,int sampled) {
            note(fps,wall,guest,sampled,0,-1,-1);
        }
        void note(int fps,long wall,long guest,int sampled,long work,long cpu,long swap) {
            note(fps,wall,guest,sampled,work,cpu,swap,-1,0);
        }
        void note(int fps,long wall,long guest,int sampled,long work,long cpu,long swap,long packed,int draws) {
            pendingGc=null;
            if (sampled!=-2) scale=sampled;
            if(endStep!=0) peak(fps,wall,work,cpu,swap,packed,draws);
            if (start==0) {
                textureStart=textures;
                start=wall;
                anchor=guest;
                return;
            }
            if (sampled>=0) minimum=minimum<0?sampled:Math.min(sampled,minimum);
            samples++;
            if(touched) inputs++;
            if(work+Math.max(0L,swap)>Math.round(1e9/fps)) overBudget++;
            advanceNs+=work;
            drawCount+=draws;
            if (packed<0) missingWork=true;
            else {
                entries+=packed>>>32;
                ticks+=packed&0xffffffffL;
            }
            if (cpu>=0) cpuNs+=cpu;
            else cpuMissing=true;
            if (swap>=0) {
                swapNs+=swap;
                commits++;
            }
            peakNs=Math.max(peakNs,work+Math.max(0L,swap));
            correction+=extra;
            rate=fps;
            if (wall-start<500_000_000L) return;
            double[] record=recent[cursor];
            record[0]=rate;
            record[1]=samples*1e9/(wall-start);
            record[2]=(double)(guest-anchor)/(wall-start);
            record[3]=correction/1e6;
            record[4]=scale;
            record[5]=minimum;
            record[6]=advanceNs/(1e6*samples);
            record[7]=cpuMissing?-1:cpuNs/(1e6*samples);
            record[8]=commits==0?-1:swapNs/(1e6*commits);
            record[9]=peakNs/1e6;
            record[10]=missingWork?-1:(double)entries/samples;
            record[11]=missingWork?-1:ticks/(1e6*samples);
            record[12]=(double)drawCount/samples;
            record[13]=endStep;
            record[14]=textureStart<0 || textures<textureStart ? -1 : (textures-textureStart)*1e9/(wall-start);
            record[15]=(scene&2)==0?-1:(scene>>>4)&15;
            record[16]=(scene>>>8)&15;
            record[17]=inputs;
            record[18]=overBudget;
            record[19]=samples;
            record[20]=windowHint;
            record[21]=vote; record[22]=minHz; record[23]=maxHz; record[24]=modeHz;
            textureStart=textures;
            keepSlow(record);
            clearCosts();
            cursor=(cursor+1)%recent.length;
            used=Math.min(used+1,recent.length);
            start=wall;
            anchor=guest;
            samples=0;
            correction=0;
            minimum=-2;
        }
        String sessionReport() {
            if (used==0 && endStep==0) return "";
            StringBuilder s=new StringBuilder();
            if(shortStalls>0 || repaidNs>0) s.append("scenePace shortStalls=").append(shortStalls)
                .append(" recoveredUs=").append(repaidNs/1000).append(" pendingUs=").append(remainingNs/1000).append('\n');
            if(used==0) s.append("采样不足半秒 · endStep=").append(endStep).append('\n');
            for(int i=0;i<spikes.length;i++) {
                long[] r=spikes[i];
                if(r[0]==0) continue;
                if(i>=9) s.append("idle ");
                s.append(String.format(Locale.ROOT,
                    "spike step=%d cap=%d stepMs=%.2f cpuMs=%.2f swapMs=%.2f draws=%d jitEntries=%d guestMticks=%.3f msaa=%d af=%d adpf=%s viewHz=%d appHz=%.1f modeHz=%.1f gcSpanMs=%.3f gcMticks=%.3f",
                    r[2],r[3],r[4]/1e6,r[5]<0?-1.0:r[5]/1e6,r[6]/1e6,r[8],
                    r[7]<0?-1:r[7]>>>32,r[7]<0?-1.0:(r[7]&0xffffffffL)/1e6,(r[9]>>>4)&15,(r[9]>>>8)&15,HINTS[(int)r[10]],
                    r[11],r[12]/100.0,r[13]/100.0,
                    r[14]<0?-1.0:(r[14]>>>32)/1000.0,r[14]<0?-1.0:(r[14]&0xffffffffL)/1e6));
                if(r[15]>=0) s.append(" skin=").append(r[15]).append(" mix=").append(r[16])
                    .append(" kernelUs=").append(r[17]/1000);
                if(r[18]>=0) s.append(" audioWaitUs=").append(r[18]).append(" drawUploadUs=").append(r[19])
                    .append(" checkpointUs=").append(r[20]);
                s.append('\n');
            }
            int beforeSlow=s.length();
            for(double[] row:slow) if(row[0]!=0) {
                if(s.length()==beforeSlow) s.append("交互慢段 · 每档最多三段 · texFPS 为纹理更新率\n");
                append(s,row);
            }
            return s.append(report()).toString();
        }
        String report() {
            if (used==0) return "";
            StringBuilder s=new StringBuilder("最近时序 · 每行约半秒 · scale 1000 为正常，负值为未采样\n");
            for (int i=used;i>0;i--) {
                append(s,recent[(cursor+recent.length-i)%recent.length]);
            }
            return s.toString();
        }
        private static void append(StringBuilder s,double[] r) {
            s.append(String.format(Locale.ROOT,
                    "cap=%d fps=%.1f clock=%.3f extraMs=%.1f scale=%d min=%d\n"+
                    "  stepMs=%.2f cpuMs=%.2f swapMs=%.2f peakMs=%.2f\n"+
                    "  jitEntries=%.0f guestMticks=%.3f draws=%.1f\n",
                    (int)r[0],r[1],r[2],r[3],(int)r[4],(int)r[5],r[6],r[7],r[8],r[9],r[10],r[11],r[12]));
            if(r[13]>0) s.append(String.format(Locale.ROOT,
                "  endStep=%.0f texFPS=%.1f msaa=%.0f af=%.0f inputSteps=%.0f overBudget=%.0f/%.0f adpf=%s viewHz=%.0f appHz=%.1f..%.1f modeHz=%.1f\n",
                r[13],r[14],r[15],r[16],r[17],r[18],r[19],HINTS[(int)r[20]],r[21],r[22],r[23],r[24]));
        }
    }

    String budgetReport() {
        if (clockCount<=0) return "";
        int n=Math.min(clockCount,guestDeltas.length);
        long total=0;
        double expected=0;
        for (int i=0;i<n;i++) {
            total+=guestDeltas[i];
            expected+=nominalNs[i];
        }
        return String.format(Locale.ROOT,"预算计时 · 最近 %d 步客体 / 名义 %.3f · 全程零增量 %d 次%s\n",
                n,total/expected,stationary,stationary==0 ? "" : " · 首次 @"+firstStationary);
    }

    String clockReport() {
        if (clockCount<=0) return "";
        int n=Math.min(clockCount,guestDeltas.length);
        long wall=0,game=0;
        for (int i=0;i<n;i++) {
            wall+=hostDeltas[i];
            game+=guestDeltas[i];
        }
        return String.format(Locale.ROOT,
                "最近 %d 步 · 客体 %.2f ms / 实际 %.2f ms · 时钟比 %.3f\n"+
                "全程最大客体步长 %.2f ms @%d · 同期实际 %.2f ms\n",
                n,game/1e6,wall/1e6,(double)game/wall,peakGuest/1e6,peakStep,hostAtPeak/1e6);
    }

    // All successful engine calls, including loading steps without a draw.
    // Keep this separate from the rolling EGL submission sample.
    void advance(long begin,long ready) {
        long ns=ready-begin;
        if (ns<0) throw new IllegalArgumentException("reversed advance clock");
        steps++;
        advanceTotal+=ns;
        if (ns>topNs[topNs.length-1]) {
            int i=topNs.length-1;
            while (i>0 && ns>topNs[i-1]) {
                topNs[i]=topNs[i-1];
                topStep[i]=topStep[i-1];
                i--;
            }
            topNs[i]=ns;
            topStep[i]=steps;
        }
        if (ns>50_000_000L) over50++;
        if (steps==1 || ns>advancePeak) {
            slowest=steps;
            advancePeak=ns;
        }
    }

    String slowReport() {
        if (steps==0) return "";
        StringBuilder text=new StringBuilder("advanceTopUs=");
        for (int i=0;i<topNs.length && topStep[i]!=0;i++) {
            if (i!=0) text.append(',');
            text.append(topStep[i]).append(':').append(topNs[i]/1000L);
        }
        return text.append('\n').toString();
    }
    String advanceReport() {
        if (steps==0) return "";
        return String.format(Locale.ROOT,"推进 %d 步 · 累计 %.2f ms · 最长 %.2f ms @%d · 超过 50 ms 共 %d 步\n",
                steps,advanceTotal/1e6,advancePeak/1e6,slowest,over50);
    }

    void sample(long begin,long ready,long submitted) {
        if (started) {
            intervals[cursor]=submitted-previous;
            work[cursor]=ready-begin;
            swap[cursor]=submitted-ready;
            cursor=(cursor+1)%intervals.length;
            size=Math.min(size+1,intervals.length);
        }
        previous=submitted;
        started=true;
    }
    private double p95(long[] values) {
        long[] copy=Arrays.copyOf(values,size);
        Arrays.sort(copy);
        return copy[(size*95+99)/100-1]/1e6;
    }
    String report() {
        if (size<10) return "提交间隔样本不足\n";
        long total=0;
        for (int i=0;i<size;i++) total+=intervals[i];
        if (total<=0) return "提交时钟无效\n";
        return String.format(Locale.ROOT,"EGL %.1f FPS · n=%d · P95 间隔 %.2f ms / 推进 %.2f ms / 交换 %.2f ms\n",
                size*1e9/total,size,p95(intervals),p95(work),p95(swap));
    }
}
