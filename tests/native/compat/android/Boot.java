package local.rd.armcheck;
import android.content.*;

public final class Boot extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        if (Intent.ACTION_BOOT_COMPLETED.equals(intent.getAction())) {
            Check.note(context, "BOOT");
            context.startActivity(new Intent(context, Check.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        }
    }
}
