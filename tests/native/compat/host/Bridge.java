package local.retrodroid.artprobe;

import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.Random;

final class Bridge {
    static { System.loadLibrary("art_smoke"); }
    private static native void bind(Class<?> type, boolean frame);

    private static int run(Method entry, int seed, boolean thumb) throws Exception {
        try {
            return (int)entry.invoke(null, seed, thumb);
        } catch (InvocationTargetException ex) {
            if (ex.getCause() instanceof IllegalStateException) throw (IllegalStateException)ex.getCause();
            throw ex;
        }
    }

    static String verify(ClassLoader child) throws Exception {
        return verify(child, false);
    }
    // frame=true requires a dedicated, current Android EGL test surface.
    static String verify(ClassLoader child, boolean frame) throws Exception {
        Class<?> cls = child.loadClass("lab.fixture.Payload");
        if (cls.getClassLoader() != child) throw new AssertionError("Parent resolved payload");
        Field calls = cls.getField("calls");
        Field value = cls.getField("value");
        if (calls.getInt(null) != 0) throw new AssertionError("Reused payload state");
        bind(cls,frame);
        Method entry = cls.getMethod("invoke", int.class, boolean.class);
        Random rng = new Random(System.nanoTime());
        int count = 0;
        StringBuilder report = new StringBuilder();
        for (boolean thumb : new boolean[]{false, true}) {
            for (int length : new int[]{7, 0, 64}) {
                int seed = rng.nextInt();
                if (length == 0) {
                    value.set(null, null);
                    try {
                        run(entry, seed, thumb);
                        throw new AssertionError("Lost Java exception");
                    } catch (IllegalStateException ex) {
                        if (!"fixture failure".equals(ex.getMessage())) throw ex;
                    }
                } else {
                    byte[] data = new byte[length];
                    rng.nextBytes(data);
                    data[0] = 0;
                    data[1] = -1;
                    int expected = seed;
                    for (byte b : data) expected = expected * 31 + (b & 255);
                    value.set(null, data);
                    int actual = run(entry, seed, thumb);
                    if (expected != actual) throw new AssertionError("Hash " + actual + " expected " + expected);
                }
                if (calls.getInt(null) != ++count) throw new AssertionError("Callback count");
            }
            report.append(thumb ? "Thumb" : "ARM").append("    7 B / exception / 64 B    OK\n");
        }
        return report.append("Java callbacks    ").append(count).append(" / 6").toString();
    }
}
