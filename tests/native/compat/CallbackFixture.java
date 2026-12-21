// D8 compiles this fixture into a standalone DEX. Never linked to a game.
public final class CallbackFixture {
    static byte[] phase = "initialized".getBytes();
    static CallbackFixture active;
    static CallbackFixture other;
    byte[] local;
    public static Object activity() { return active; }
    public static Object checked() {
        if (active == null) System.out.println("missing");
        return active;
    }
    public void onCreate() { local = phase; }
    public void onPause() { local = "suspended".getBytes(); }
    public byte[] snapshot() { return local; }
    public void badUpdate() { local = phase; forbidden(); }
    private static byte[] label() { return "ready".getBytes(); }
    public static void create() { phase = "created".getBytes(); }
    public static void resume() { phase = label(); }
    public static void pause() { phase = "paused".getBytes(); }
    public static byte[] current() { return phase; }
    public static byte[] recursive() { return recursive(); }
    public static byte[] forbidden() { return System.getProperty("user.home").getBytes(); }
    public static int wrongType() { return 7; }
    public static void partial() { phase = "invalid".getBytes(); forbidden(); }
}
