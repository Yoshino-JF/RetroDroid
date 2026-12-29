package local.retrodroid.host;

final class WindowExitCheck {
    private static void check(WindowStats.Phase phase,Throwable error,boolean stopping,String outcome) {
        String s=WindowStats.exitLine(phase,error,stopping,8272,8260,123);
        if (!s.startsWith("windowEnd="+outcome+" phase="+phase+" completed=8272 swaps=8260 touchEvents=123")
                || !s.endsWith("\n") || s.contains("private") || s.contains("content://"))
            throw new AssertionError(s);
    }
    public static void main(String[] args) {
        check(WindowStats.Phase.CLOSE,null,true,"stop");
        check(WindowStats.Phase.ADVANCE,new IllegalStateException("render failed"),false,"native_step");
        check(WindowStats.Phase.ADVANCE,new IllegalArgumentException("invalid touch batch"),false,"step_rejected");
        check(WindowStats.Phase.CLOCK,new IllegalArgumentException("guest clock before frame deadline"),false,"deadline");
        check(WindowStats.Phase.ADVANCE,new java.io.UncheckedIOException(
              new java.io.IOException("content://private")),false,"save_io");
        check(WindowStats.Phase.SWAP,new IllegalStateException("EGL 画面提交失败"),false,"egl_swap");
        check(WindowStats.Phase.OPEN,new OutOfMemoryError("private"),false,"memory");
        check(WindowStats.Phase.INPUT,new RuntimeException("content://private"),false,"other");
        check(WindowStats.Phase.CLOSE,new IllegalStateException("session release failed"),true,"release");
        String[] reasons={"unknown","platform","reachability","jni","tick_limit","import_limit",
                          "render_stop","guest_clock","www","file","render_call","render_execution_limit",
                          "render_cpu_exit","render_guest_code","render_deadlock","render_audio_timeout",
                          "render_mixer","render_thread"};
        for(int i=0;i<reasons.length;i++) {
            if(!WindowStats.nativeLine(-2-i).equals("nativeCause="+reasons[i]+" status="+(-2-i)+"\n"))
                throw new AssertionError(reasons[i]);
        }
        System.out.println("PASS 9 window exit cases including redaction and 18 native categories");
    }
}
