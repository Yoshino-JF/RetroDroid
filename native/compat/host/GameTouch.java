package local.retrodroid.host;

import android.view.MotionEvent;
import android.view.View;

// Install one listener per view. Call cancel on pause and before replacing it.
public final class GameTouch implements View.OnTouchListener {
    private final int width,height;
    private final TouchSlots slots;

    public GameTouch(int width,int height,int contacts,TouchSlots.Sink sink){
        if(width<=0 || height<=0)throw new IllegalArgumentException("Empty guest dimensions");
        this.width=width;
        this.height=height;
        slots=new TouchSlots(contacts,sink);
    }
    public void cancel(){slots.cancel();}
    @Override public boolean onTouch(View v,MotionEvent e){
        int action=e.getActionMasked(),index=e.getActionIndex();
        if(action==MotionEvent.ACTION_CANCEL || v.getWidth()<=0 || v.getHeight()<=0){
            slots.cancel();return true;
        }
        if(action==MotionEvent.ACTION_DOWN)slots.cancel();
        if(action!=MotionEvent.ACTION_MOVE && action!=MotionEvent.ACTION_DOWN &&
                action!=MotionEvent.ACTION_POINTER_DOWN && action!=MotionEvent.ACTION_POINTER_UP &&
                action!=MotionEvent.ACTION_UP)return true;
        int w=v.getWidth(),h=v.getHeight(),gw=width,gh=height;
        float scale=DisplayLayout.scale(w,h,gw,gh);
        for(int i=0;i<e.getPointerCount();i++){
            if(action!=MotionEvent.ACTION_MOVE && i!=index)continue;
            float gx=DisplayLayout.toGuest(e.getX(i),w,gw,scale),gy=DisplayLayout.toGuest(e.getY(i),h,gh,scale);
            int x=DisplayLayout.clamp(gx,gw),y=DisplayLayout.clamp(gy,gh);
            if(action==MotionEvent.ACTION_DOWN || action==MotionEvent.ACTION_POINTER_DOWN){
                if(gx<0 || gx>=gw || gy<0 || gy>=gh)continue;
                slots.down(e.getPointerId(i),x,y);
            } else slots.update(e.getPointerId(i),x,y,action!=MotionEvent.ACTION_MOVE);
        }
        if(action==MotionEvent.ACTION_UP)slots.cancel();
        return true;
    }
}
