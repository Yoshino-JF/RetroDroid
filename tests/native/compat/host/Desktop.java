package local.retrodroid.artprobe;

import java.io.File;
import java.net.URL;
import java.net.URLClassLoader;

public final class Desktop {
    public static void main(String[] args) throws Exception {
        for (int pass = 1; pass <= 2; ++pass) {
            try (URLClassLoader child = new URLClassLoader(new URL[]{new File(args[0]).toURI().toURL()})) {
                System.out.println("Desktop JVM loader " + pass + " PASS\n" + Bridge.verify(child));
            }
        }
    }
}
