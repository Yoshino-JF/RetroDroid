package local.retrodroid.ioslab;

import android.app.Activity;
import android.graphics.Typeface;
import android.opengl.GLSurfaceView;
import android.os.Bundle;
import android.view.Gravity;
import android.view.MotionEvent;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.nio.ByteBuffer;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

public final class Probe extends Activity implements GLSurfaceView.Renderer {
    static { System.loadLibrary("rdprobe"); }
    private static native int draw(ByteBuffer state,int width,int height,int x,int y);
    private static native int transition(ByteBuffer state,int event);
    private static final int CREATE=0, RESUME=1, PAUSE=2;
    private final ByteBuffer state=ByteBuffer.allocateDirect(64);
    private volatile boolean active;
    private boolean failed;

    private GLSurfaceView surface;
    private TextView status;
    private volatile long point=-1;
    private int width,height,lastResult;

    private TextView label(String text,int size,int color){
        TextView v=new TextView(this);
        v.setText(text);
        v.setTextSize(size);
        v.setTextColor(color);
        v.setGravity(Gravity.CENTER);
        v.setTypeface(Typeface.MONOSPACE);
        int pad=(int)(16*getResources().getDisplayMetrics().density);
        v.setPadding(pad,pad,pad,pad);
        return v;
    }
    @Override public void onCreate(Bundle saved){
        super.onCreate(saved);
        LinearLayout panel=new LinearLayout(this);
        panel.setBackgroundColor(0xff091421);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.addView(label("RETRODROID   /   ARM64 LAB",16,0xff62f6d5));
        surface=new GLSurfaceView(this);
        status=label("Objective-C · 等待首帧",13,0xffd2e3f0);
        notifyDelegate(CREATE);
        surface.setEGLContextClientVersion(2);
        surface.setRenderer(this);
        surface.setRenderMode(GLSurfaceView.RENDERMODE_WHEN_DIRTY);
        surface.setOnTouchListener((v,e)->{
            int action=e.getActionMasked();
            if(action==MotionEvent.ACTION_CANCEL) point=-1;
            else if(action==MotionEvent.ACTION_DOWN || action==MotionEvent.ACTION_MOVE){
                int x=Math.max(0,(int)e.getX()),y=Math.max(0,(int)e.getY());
                point=((long)x<<32)|(y&0xffffffffL);
            }else return true;
            surface.requestRender();
            return true;
        });
        panel.addView(surface,new LinearLayout.LayoutParams(-1,0,1f));
        panel.addView(status);
        setContentView(panel);
    }
    @Override public void onSurfaceCreated(GL10 gl,EGLConfig config){lastResult=0;}
    @Override public void onSurfaceChanged(GL10 gl,int w,int h){
        width=w;height=h;point=-1;lastResult=0;
    }
    @Override public void onDrawFrame(GL10 gl){
        if(!active)return;
        long p=point;
        int x=p<0?width/2:Math.min(width-1,(int)(p>>>32));
        int y=p<0?height/2:Math.min(height-1,(int)p);
        int result=draw(state,width,height,x,y);
        if(result!=lastResult){
            lastResult=result;
            String s=result>0 ? "Objective-C · "+result+" 个矩形 · 拖动定位" : "诊断码 "+result;
            status.post(()->status.setText(s));
        }
    }
    private void notifyDelegate(int event){
        if(failed)return;
        int result=transition(state,event);
        if(result<0){
            failed=true;
            status.setText("生命周期诊断码 "+result);
        }
    }
    @Override protected void onPause(){
        active=false;
        surface.onPause(); // wait for any in-flight draw before updating state
        notifyDelegate(PAUSE);
        super.onPause();
    }
    @Override protected void onResume(){
        super.onResume();
        notifyDelegate(RESUME);
        active=!failed;
        surface.onResume();
        surface.requestRender();
    }
}
