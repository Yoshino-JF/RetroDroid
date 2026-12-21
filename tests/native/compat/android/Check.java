package local.rd.armcheck;
import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import java.io.*;

public final class Check extends Activity {
    private static native int color();
    static void note(Context c, String message) {
        Log.i("RDArmCheck", message);
        try (FileOutputStream file = c.openFileOutput("result.txt", MODE_APPEND)) {
            file.write((message + "\n").getBytes("UTF-8"));
            file.getFD().sync();
        } catch (IOException e) { throw new IllegalStateException(e); }
    }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        note(this, "CREATE");
        // The lab preloads an APK without PackageInstaller's native library
        // directory. Load this uncompressed, aligned library from our own APK.
        System.load(getApplicationInfo().sourceDir + "!/lib/armeabi-v7a/librdcheck.so");
        final int value = color();
        if (android.os.Process.is64Bit() || value != 0xff19a582) throw new AssertionError("ARM32 JNI");
        note(this, "JNI32");
        setContentView(new View(this) {
            boolean first = true;
            @Override protected void onDraw(Canvas canvas) {
                canvas.drawColor(value);
                if (first) {
                    first = false;
                    note(Check.this, "DRAW " + getWidth() + "x" + getHeight());
                }
            }
        });
    }
    @Override protected void onResume() {
        super.onResume();
        note(this, "RESUME");
    }
}
