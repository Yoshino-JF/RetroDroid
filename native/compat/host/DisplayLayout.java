package local.retrodroid.host;

// The guest keeps its original coordinate system. HUD hit tests use the
// same centered rectangle as the orthographic projection on the GPU.
public final class DisplayLayout {
    public static int fitAxis(int available,int cross,int units,int crossUnits){
        return Math.min(available,Math.round((float)cross*units/crossUnits));
    }
    // Bound the EGL buffer, not the view or the guest coordinate system.
    public static int[] wideBuffer(int w,int h,int maxW,int maxH){
        if(w<=0 || h<=0 || maxW<=0 || maxH<=0)throw new IllegalArgumentException("Empty surface");
        double scale=Math.min(1.0,Math.min((double)maxW/w,(double)maxH/h));
        return new int[]{Math.max(1,(int)Math.round(w*scale)),Math.max(1,(int)Math.round(h*scale))};
    }
    public static float scale(int vw,int vh,int logicalW,int logicalH){
        return Math.min(vw/(float)logicalW,vh/(float)logicalH);
    }
    public static float toGuest(float screen,int extent,int units,float scale){
        return (screen-extent*0.5f)/scale+units*0.5f;
    }
    public static float toWindow(float guest,int extent,int units,float scale){
        return (guest-units*0.5f)*scale+extent*0.5f;
    }
    public static int clamp(float p,int limit){
        return Math.max(0,Math.min(limit-1,Math.round(p)));
    }
}
