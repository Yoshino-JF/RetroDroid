// D8 compiles this fixture into a standalone DEX. Never linked to a game.
public final class CallbackFixture {
    public static byte[] skipSuffix(int id, android.content.Context context) throws java.io.IOException {
        java.io.InputStream input = context.getResources().openRawResource(id);
        input.skip(id);
        byte[] out = new byte[input.available()];
        input.read(out, 0, out.length);
        input.close();
        return out;
    }
    public static byte[] skipCount(int id, android.content.Context context) throws java.io.IOException {
        java.io.InputStream input = context.getResources().openRawResource(id);
        byte[] out = new byte[(int)input.skip(id)];
        input.read(out);
        input.close();
        return out;
    }
    public static byte[] skipClosed(int id, android.content.Context context) throws java.io.IOException {
        java.io.InputStream input = context.getResources().openRawResource(id);
        input.close();
        input.skip(id);
        return null;
    }
    static android.content.Context context;
    static android.content.res.Resources resources;
    static android.content.res.AssetManager assets;
    public CallbackFixture(android.content.Context value, Object view) { context = value; }
    private static native void nativeStart();
    public static void initResources() {
        nativeStart();
        resources = context.getResources();
        assets = context.getAssets();
        stream = null;
    }
    public static byte[] readBound(int id) throws java.io.IOException {
        java.io.InputStream input = resources.openRawResource(id);
        int n = input.available();
        byte[] result = new byte[n];
        input.read(result, 0, n);
        input.close();
        return result;
    }
    static java.io.InputStream stream;
    public static byte[] indexedBytes(int index) throws java.io.IOException {
        stream = resources.openRawResource(0x7f000001 + index);
        byte[] result = new byte[stream.available()];
        stream.read(result);
        stream.close();
        stream = null;
        return result;
    }
    public static int indexedLength(int index) throws java.io.IOException {
        stream = resources.openRawResource(0x7f000001 + index);
        int result = stream.available();
        stream.close();
        stream = null;
        return result;
    }
    public static byte[] loadResource(int id, android.content.Context context) throws java.io.IOException {
        stream = context.getResources().openRawResource(id);
        int len = stream.available();
        byte[] out = new byte[len];
        stream.read(out,0,len);
        stream.close();
        stream = null;
        return out;
    }
    public static byte[] wrongResource(int id, android.content.Context context) throws java.io.IOException {
        stream = context.getResources().openRawResource(0);
        return null;
    }
    public static byte[] readClosed(int id, android.content.Context context) throws java.io.IOException {
        java.io.InputStream input = context.getResources().openRawResource(id);
        input.close();
        return new byte[input.available()];
    }
    public static byte[] readOverrun(int id, android.content.Context context) throws java.io.IOException {
        java.io.InputStream input = context.getResources().openRawResource(id);
        byte[] out = new byte[1];
        input.read(out, 1, 1);
        return out;
    }
    static String surfaceFormat;
    public static void selectFormat() { surfaceFormat = "demo"; }
    public static byte[] formatBytes() { return surfaceFormat.getBytes(); }
    public static byte[] otherFormatBytes() { return surfaceFormat.getBytes(); }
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
    private static byte[] encode(String value) { return value.getBytes(); }
    private static byte[] forward(String value) { return encode(value); }
    public static byte[] viaParameter() { return forward("through two frames"); }
    private static String decorate(String value) {
        return new StringBuilder().append("[").append(value).append("]").toString();
    }
    private static String relayText(String value) { return decorate(value); }
    public static byte[] viaText() { return encode(relayText(decorate("guest"))); }
    public static String textEntry() { return "internal only"; }
    private static String nullText(String value) { return null; }
    public static byte[] viaNullText() { return encode(nullText("guest")); }
    private static Object objectText(String value) { return value; }
    public static byte[] viaObjectText() { return encode((String) objectText("guest")); }
    private static String recursiveText(String value) { return recursiveText(value); }
    public static byte[] textCycle() { return encode(recursiveText("guest")); }
    private static String doubleText(String value) {
        return new StringBuilder().append(value).append(value).toString();
    }
    public static byte[] oversizedText() {
        String value = doubleText(doubleText(doubleText("123456789")));
        return encode(doubleText(doubleText(doubleText(doubleText(value)))));
    }
    private static String throwText(String value) { throw null; }
    public static byte[] catchText() {
        try { return encode(throwText("guest")); }
        catch (NullPointerException expected) { return encode(decorate("caught")); }
    }
    private static byte[] fail(String ignored) { throw null; }
    public static byte[] catchNested() {
        try { return fail("test"); }
        catch (NullPointerException expected) { return encode("caught in caller"); }
    }
    public static byte[] escapeNested() { return fail("test"); }
    private static byte[] cycle(String value) { return cycle(value); }
    public static byte[] cycleRoot() { return cycle("budget"); }
    private static byte[] blocked(String name) { return System.getProperty(name).getBytes(); }
    public static byte[] cannotCatchInterpreterError() {
        try { return blocked("user.home"); }
        catch (Throwable ignored) { return encode("wrong"); }
    }
    public static byte[] describe() {
        return new StringBuilder().append("lab").append("-ready").toString().getBytes();
    }
    public static void create() { phase = "created".getBytes(); }
    public static void resume() { phase = label(); }
    public static void pause() { phase = "paused".getBytes(); }
    public static byte[] current() { return phase; }
    public static byte[] recursive() { return recursive(); }
    public static byte[] handledNull() {
        try { throw null; }
        catch (IllegalArgumentException wrong) { return "wrong".getBytes(); }
        catch (NullPointerException expected) { return "caught".getBytes(); }
    }
    public static byte[] unmatchedNull() {
        try { throw null; }
        catch (IllegalStateException wrong) { return "wrong".getBytes(); }
    }
    public static byte[] forbiddenCatch() {
        try { return System.getProperty("user.home").getBytes(); }
        catch (Throwable ignored) { return "wrong".getBytes(); }
    }
    public static byte[] forbidden() { return System.getProperty("user.home").getBytes(); }
    public static int wrongType() { return 7; }
    public static void partial() { phase = "invalid".getBytes(); forbidden(); }
}
