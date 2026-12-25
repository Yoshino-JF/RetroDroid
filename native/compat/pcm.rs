//! Offline streaming PCM sink. Two 10 ms periods of complete frames form
//! our minimum. This models a virtual device, not a hardware latency query.
use std::collections::VecDeque;
pub const BAD_VALUE:i32=-2;
pub const INVALID_OPERATION:i32=-3;
pub const MAX_BYTES:usize=4<<20;
const STOPPED:i32=1;
const PAUSED:i32=2;
const PLAYING:i32=3;

fn frame_size(mask:i32,format:i32)->Option<usize>{
    let channels=match mask {2|4=>1,3|12=>2,_=>return None};
    let sample=match format {2=>2,3=>1,_=>return None};
    Some(channels*sample)
}
pub fn minimum(hz:i32,mask:i32,format:i32)->i32{
    if !(4000..=192000).contains(&hz){return BAD_VALUE}
    let Some(frame)=frame_size(mask,format) else {return BAD_VALUE};
    ((hz+99)/100)*2*frame as i32
}
pub struct Track{
    hz:u32,frame:usize,capacity:usize,bytes:VecDeque<u8>,
    head:u32,state:i32,last_us:u64,subframe:u64,
    // Like subframe, this is in millionths of one sample frame.
    borrowed:u64,
    pub writes:u64,pub accepted:u64,
}
impl Track{
    pub fn new(hz:i32,mask:i32,format:i32,capacity:i32,mode:i32)->Result<Self,i32>{
        let min=minimum(hz,mask,format);
        if mode!=1 || min<0 || capacity<min || capacity as usize>MAX_BYTES {return Err(BAD_VALUE)}
        let frame=frame_size(mask,format).unwrap();
        let capacity=capacity as usize;
        if capacity%frame!=0 {return Err(BAD_VALUE)}
        Ok(Self{hz:hz as u32,frame,capacity,bytes:VecDeque::with_capacity(capacity),
            head:0,state:STOPPED,last_us:0,subframe:0,borrowed:0,writes:0,accepted:0})
    }
    fn consume(&mut self,n:usize)->usize{
        let frames=n.min(self.bytes.len()/self.frame);
        self.bytes.drain(..frames*self.frame);
        self.head=self.head.wrapping_add(frames as u32);
        frames
    }
    pub fn wait_us(&self,now_us:u64)->u64{
        if self.state!=PLAYING {return 0}
        let hz=self.hz as u64;
        let elapsed=now_us.saturating_sub(self.last_us);
        self.borrowed.saturating_sub(elapsed.saturating_mul(hz)).div_ceil(hz)
    }
    pub fn tick(&mut self,now_us:u64){
        let elapsed=now_us.saturating_sub(self.last_us);
        self.last_us=self.last_us.max(now_us);
        if self.state!=PLAYING {return}
        let units=elapsed.saturating_mul(self.hz as u64).saturating_add(self.subframe);
        let paid=units.min(self.borrowed);
        self.borrowed-=paid;
        let units=units-paid;
        self.consume((units/1_000_000).min(u32::MAX as u64) as usize);
        self.subframe=if self.bytes.len()<self.frame {0}else{units%1_000_000};
    }
    pub fn head(&self)->i32{self.head as i32}
    pub fn state(&self)->i32{self.state}
    pub fn rate(&self)->i32{self.hz as i32}
    pub fn frames(&self)->i32{(self.capacity/self.frame) as i32}
    pub fn play(&mut self){self.state=PLAYING;}
    pub fn pause(&mut self){self.state=PAUSED;}
    pub fn flush(&mut self){
        if self.state!=PLAYING {self.bytes.clear();self.head=0;self.subframe=0;self.borrowed=0;}
    }
    pub fn stop(&mut self){self.state=STOPPED;self.flush();}
    pub fn write(&mut self,src:&[u8],offset:i32,size:i32,blocking:bool)->i32{
        if offset<0||size<0||size as usize>MAX_BYTES{return BAD_VALUE}
        let (start,n)=(offset as usize,size as usize);
        let Some(src)=src.get(start..start+n) else{return BAD_VALUE};
        let n=src.len()/self.frame*self.frame;
        let mut done=0;
        while done<n {
            if self.bytes.len()==self.capacity {
                if !blocking || self.state!=PLAYING {break}
                // In an offline run advance the sink by the required whole
                // frames instead of sleeping the interpreter's other threads.
                let frames=self.consume((n-done)/self.frame) as u64;
                // Account for the partially played frame only once. Keep
                // fractions exact across writes and round only in wait_us.
                self.borrowed=self.borrowed.saturating_add(frames*1_000_000-self.subframe);
                self.subframe=0;
            }
            let take=(n-done).min(self.capacity-self.bytes.len());
            self.bytes.extend(&src[done..done+take]);
            done+=take;
        }
        self.writes+=1;
        self.accepted+=done as u64;
        done as i32
    }
}

// The JNI return has already been marshalled. sleep_ms sets r0 to zero,
// so preserve the byte count across the guest-only context switch.
pub(crate) fn defer_worker(e:&mut crate::Emu,wait_us:u64)->Option<crate::hle::Flow>{
    if wait_us==0 || e.hle.threads.cur==0 {return None}
    let count=e.cpu.r[0];
    let flow=crate::hle::thread::sleep_ms(e,wait_us as f64/1000.);
    e.ret(count);
    Some(flow)
}

#[cfg(compat_test)]
pub(crate) mod tests {
    use super::*;
    pub fn run(){
        periods();timing();queue();blocking_clock();fractional_clock();large_write();
        println!("PASS offline PCM minimum, timing, paused and blocking writes, bounds");
    }
    fn periods(){
        assert_eq!(minimum(44100,12,2),3528);
        assert_eq!(minimum(48000,4,3),960);
        assert_eq!(minimum(11025,3,2),888);
        for (hz,m,f) in [(-1,12,2),(44100,0,2),(44100,12,42)] {assert_eq!(minimum(hz,m,f),BAD_VALUE);}
        for cap in [0,3527,3529,i32::MAX]{assert!(Track::new(44100,12,2,cap,1).is_err());}
        assert!(Track::new(44100,12,2,3528,0).is_err());
    }
    fn timing(){
        let mut t=Track::new(44100,12,2,3528,1).unwrap();
        assert_eq!((t.state(),t.rate(),t.frames()),(STOPPED,44100,882));
        assert_eq!(t.write(&[42;4000],3,3536,true),3528);
        t.tick(123);t.play();
        for i in 1..=10 {t.tick(123+i*1000);}
        assert_eq!(t.head(),441);
        t.pause();t.tick(20000);assert_eq!(t.head(),441);
        t.play();t.flush();t.tick(40000);assert_eq!(t.head(),882);
        t.tick(50000);assert_eq!(t.head(),882);
        t.stop();assert_eq!((t.head(),t.state()),(0,STOPPED));
    }
    fn blocking_clock(){
        let frame_block=[0;3528];
        for blocking in [false,true] {
            let mut t=Track::new(44100,12,2,3528,1).unwrap();
            t.tick(0);t.play();
            assert_eq!(t.write(&frame_block,0,3528,blocking),3528);
            assert_eq!(t.write(&frame_block,0,3528,blocking),if blocking {3528}else{0});
            assert_eq!(t.head(),if blocking {882}else{0});
            assert_eq!(t.wait_us(0),if blocking {20_000}else{0});
            t.tick(20_000);
            assert_eq!(t.head(),882,"count the first period only once");
            assert_eq!(t.wait_us(20_000),0);
            t.tick(40_000);
            assert_eq!(t.head(),if blocking {1764}else{882});
        }
    }
    fn fractional_clock(){
        let mut t=Track::new(44100,12,2,3528,1).unwrap();
        t.play();
        assert_eq!(t.write(&[0;3528],0,3528,true),3528);
        t.tick(10);
        assert_eq!(t.write(&[0;4],0,4,true),4);
        assert_eq!(t.wait_us(10),13);
        t.tick(22);
        assert_eq!(t.wait_us(22),1);
        t.tick(23);
        assert_eq!(t.write(&[0;4],0,4,true),4);
        assert_eq!(t.wait_us(45),1);
        t.tick(68);assert_eq!(t.head(),2);
        t.tick(69);assert_eq!(t.head(),3);
    }
    fn large_write(){
        let mut t=Track::new(44100,12,2,3528,1).unwrap();
        t.play();
        assert_eq!(t.write(&[0;14112],0,14112,true),14112);
        assert_eq!((t.head(),t.wait_us(0)),(2646,60_000));
        t.tick(15_000);
        t.pause();t.tick(30_000);t.play();
        assert_eq!(t.wait_us(30_000),45_000);
        t.tick(75_000);assert_eq!(t.head(),2646);
        t.tick(95_000);assert_eq!(t.head(),3528);
        for stop in [false,true] {
            assert_eq!(t.write(&[0;7056],0,7056,true),7056);
            if stop {t.stop();} else {t.pause();t.flush();}
            t.play();
            assert_eq!((t.head(),t.wait_us(95_000)),(0,0));
        }
    }
    fn queue(){
        let mut t=Track::new(8000,4,2,320,1).unwrap();
        t.play();
        assert_eq!(t.write(&[1;322],0,322,false),320);
        assert_eq!(t.write(&[2;20],0,20,false),0);
        assert_eq!(t.write(&[2;660],1,659,true),658);
        assert_eq!(t.head(),329);
        assert!(t.bytes.iter().all(|v|*v==2));
        t.pause();t.flush();assert_eq!(t.head(),0);
        assert_eq!(t.write(&[0,1,2,3],1,3,false),2);
        assert_eq!(t.bytes,VecDeque::from([1,2]));
        for (off,len) in [(-1,1),(0,-1),(2,3),(i32::MAX,2)]{assert_eq!(t.write(&[0;4],off,len,true),BAD_VALUE);}
        assert_eq!(t.write(&[0;4],4,0,true),0);
        assert_eq!(INVALID_OPERATION,-3);
    }
}
