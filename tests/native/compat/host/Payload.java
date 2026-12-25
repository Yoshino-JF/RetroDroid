package lab.fixture;

// This class lives only in the standalone DEX or child JAR.
public final class Payload {
    public static native int invoke(int seed, boolean thumb);
    public static int calls;
    public static byte[] value;
    public static byte[] bytes() {
        calls++;
        if (value == null) throw new IllegalStateException("fixture failure");
        return value.clone();
    }
}
