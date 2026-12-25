package local.retrodroid.host;

// Android pointer IDs may be sparse; the guest uses a small, dense table.
// Never renumber surviving contacts when a lower slot is released.
public final class TouchSlots {
    public interface Sink { void send(int op,int x,int y,int slot); }
    private final Sink sink;
    private final int[] ids,xs,ys;
    public TouchSlots(Sink sink){this(2,sink);}
    public TouchSlots(int count,Sink sink){
        if(count<1 || count>32)throw new IllegalArgumentException("Invalid contact count");
        this.sink=java.util.Objects.requireNonNull(sink);
        ids=new int[count];xs=new int[count];ys=new int[count];
        java.util.Arrays.fill(ids,-1);
    }
    private int find(int id){
        for(int i=0;i<ids.length;i++) if(ids[i]==id)return i;
        return -1;
    }
    public void down(int id,int x,int y){
        if(id<0 || find(id)>=0)return;
        int i=find(-1);
        if(i<0)return;
        ids[i]=id;xs[i]=x;ys[i]=y;
        sink.send(21,x,y,i);
    }
    public void update(int id,int x,int y,boolean up){
        int i=find(id);
        if(id<0 || i<0)return;
        if(!up && xs[i]==x && ys[i]==y)return;
        xs[i]=x;ys[i]=y;
        if(up)ids[i]=-1;
        sink.send(up?23:22,x,y,i);
    }
    public void cancel(){
        for(int i=0;i<ids.length;i++)if(ids[i]>=0)update(ids[i],xs[i],ys[i],true);
    }
}
