package local.retrodroid.ioslab;

import android.app.Activity;
import android.graphics.Typeface;
import android.opengl.GLSurfaceView;
import android.os.Bundle;
import android.view.Gravity;
import android.view.MotionEvent;
import android.widget.LinearLayout;
import android.widget.TextView;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

public final class Probe extends Activity implements GLSurfaceView.Renderer {
    static { System.loadLibrary("rdprobe"); }
    private static native int draw(int width,int height,int x,int y);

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
    @Override public void onCreate(Bundle state){
        super.onCreate(state);
        LinearLayout panel=new LinearLayout(this);
        panel.setBackgroundColor(0xff091421);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.addView(label("RETRODROID   /   ARM64 LAB",16,0xff62f6d5));
        surface=new GLSurfaceView(this);
        status=label("自建样本 · 等待首帧",13,0xffd2e3f0);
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
        long p=point;
        int x=p<0?width/2:Math.min(width-1,(int)(p>>>32));
        int y=p<0?height/2:Math.min(height-1,(int)p);
        int result=draw(width,height,x,y);
        if(result!=lastResult){
            lastResult=result;
            String s=result>0 ? "自建样本 · "+result+" 个矩形 · 拖动定位" : "诊断码 "+result;
            status.post(()->status.setText(s));
        }
    }
    @Override protected void onPause(){surface.onPause();super.onPause();}
    @Override protected void onResume(){super.onResume();surface.onResume();surface.requestRender();}
}
