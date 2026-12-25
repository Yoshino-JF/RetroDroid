package local.retrodroid.host;

import java.util.ArrayList;
import java.util.List;

public final class LayoutTest {
    public static void main(String[] args)throws Exception{
        for(int[] s:new int[][]{{2624,1280},{1564,720},{3200,1440},{1920,1080},{854,480},{2700,1080}}){
            int[] v=DisplayLayout.wideBuffer(s[0],s[1],1600,720);
            if(v[0]>1600 || v[1]>720 || v[0]>s[0] || v[1]>s[1] ||
                    Math.abs(v[0]*s[1]-v[1]*s[0])>Math.max(s[0],s[1])/2)
                throw new AssertionError("oversized or distorted surface");
        }
        System.out.println("PASS bounded wide buffer, six layouts");
        List<String> events=new ArrayList<>();
        TouchSlots t=new TouchSlots((op,x,y,s)->events.add(op+"/"+s+"/"+x+"/"+y));
        t.down(7,1,2);t.down(29,3,4);t.down(6,9,9);t.down(7,1,2);
        t.update(7,1,2,false);t.update(7,5,6,true);t.update(29,7,8,false);
        t.update(6,0,0,true);t.down(8,9,10);t.cancel();t.cancel();
        if(!events.equals(List.of("21/0/1/2","21/1/3/4","23/0/5/6","22/1/7/8",
                "21/0/9/10","23/0/9/10","23/1/7/8")))throw new AssertionError(events);
        System.out.println("PASS touch slots, overflow, index change, release and cancel");
        for(int[] dim:new int[][]{{1280,720},{1600,720},{2400,1080},{3120,1440},{1920,1200},{854,480}}){
            int w=dim[0],h=dim[1];
            float scale=DisplayLayout.scale(w,h,854,480);
            for(int x=0;x<854;x++){
                float p=DisplayLayout.toWindow(x,w,854,scale);
                if(DisplayLayout.clamp(DisplayLayout.toGuest(p,w,854,scale),854)!=x)throw new AssertionError("X");
            }
            for(int y=0;y<480;y++){
                float p=DisplayLayout.toWindow(y,h,480,scale);
                if(DisplayLayout.clamp(DisplayLayout.toGuest(p,h,480,scale),480)!=y)throw new AssertionError("Y");
            }
        }
        if(DisplayLayout.toGuest(150,1600,854,1.5f)>=0 ||
                DisplayLayout.toGuest(800,1600,854,1.5f)!=427)throw new AssertionError("HUD origin");
        System.out.println("PASS centered HUD roundtrip at six aspect ratios and resolutions");
        events.clear();
        TouchSlots single=new TouchSlots(1,(op,x,y,id)->events.add(op+"/"+id));
        single.down(-1,0,0);single.down(5,1,1);single.down(7,1,1);single.cancel();
        if(!events.equals(List.of("21/0","23/0")))throw new AssertionError(events);
        if(!java.util.Arrays.equals(DisplayLayout.wideBuffer(3200,1440,3200,1440),new int[]{3200,1440}))
            throw new AssertionError("Native buffer");
    }
}
