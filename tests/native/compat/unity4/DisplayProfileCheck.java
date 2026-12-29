package local.retrodroid.host;

public final class DisplayProfileCheck {
    private static void check(boolean ok) {
        if(!ok) throw new AssertionError();
    }
    public static void main(String[] args) {
        DisplayProfile invalid=new DisplayProfile(-1,0,144);
        check(invalid.msaa==4 && invalid.af==8 && invalid.rate==60);
        for(int aa:DisplayProfile.AA) for(int af:DisplayProfile.AF) for(int hz:DisplayProfile.FPS) {
            DisplayProfile p=new DisplayProfile(aa,af,hz);
            check(p.msaa==aa && p.af==af && p.rate==hz);
            check(p.cap(144)==hz && p.cap(119.9f)==hz && p.cap(89.9f)==Math.min(hz,90));
            check(p.cap(60)==60 && p.cap(Float.NaN)==60);
            check(Math.abs(DisplayProfile.period(hz)*hz-1_000_000_000L)<=hz/2);
        }
        check(DisplayProfile.actual(0,60).contains("待进入场景"));
        check(DisplayProfile.actual(2,60).contains("关闭"));
        check(DisplayProfile.actual(2|4<<4|2<<8,90).equals("场景 MSAA 4×     AF 2×     帧率上限 90"));
        System.out.println("PASS 48 independent combinations, refresh fallback, periods and actual labels");
    }
}
