//! Probe-only JNI adapter for the offline streaming sink.
use super::{ArgSrc,JObj,VaArgs,METHOD_BASE,read_args,parse_sig};
use crate::{Emu,pcm::{minimum,Track,BAD_VALUE,INVALID_OPERATION},platform::JValue::{self,*}};
pub const CLASS:&str="android/media/AudioTrack";
fn log(s:String){crate::probe::emit(&s)}
pub fn construct(e:&mut Emu,mid:u32,kind:u32)->u32{
    let m=&e.hle.jni.methods[mid.wrapping_sub(METHOD_BASE) as usize];
    assert_eq!((m.class.as_str(),m.name.as_str()),(CLASS,"<init>"));
    assert!(matches!(m.sig.as_str(),"(IIIIII)V"|"(IIIIIII)V"),"AudioTrack ctor {}",m.sig);
    let src=match kind{
        0=>ArgSrc::Va(VaArgs::from_call(e,3)),
        1=>ArgSrc::Va(VaArgs::from_va_list(e.arg(3))),
        _=>ArgSrc::Arr(e.arg(3)),
    };
    let args=read_args(e,&parse_sig(&m.sig).0,src);
    let [Int(_stream),Int(hz),Int(mask),Int(format),Int(cap),Int(mode),..]=args.as_slice() else{panic!("AudioTrack arguments")};
    log(format!("PCM open hz={hz} mask={mask} format={format} bytes={cap} mode={mode}"));
    assert!(e.hle.jni.tracks.len()<8,"too many simultaneous tracks");
    let track=Track::new(*hz,*mask,*format,*cap,*mode).expect("unsupported AudioTrack parameters");
    let id=e.hle.jni.new_obj(JObj::Other(CLASS.into()));
    e.hle.jni.tracks.insert(id,track);
    id
}
pub fn call(e:&mut Emu,name:&str,sig:&str,args:&[JValue])->JValue{
    let id=e.arg(1);
    match (name,sig,args){
        ("getMinBufferSize","(III)I",[Int(hz),Int(mask),Int(fmt)])=>{
            let n=minimum(*hz,*mask,*fmt);
            log(format!("PCM minimum hz={hz} mask={mask} format={fmt} bytes={n}"));
            return Int(n)
        }
        ("release","()V",[])=>{
            if let Some(t)=e.hle.jni.tracks.remove(&id){
                log(format!("PCM release writes={} accepted={}",t.writes,t.accepted));
            }
            return Void
        }
        ("getState","()I",[])=>return Int(e.hle.jni.tracks.contains_key(&id) as i32),
        _=>()
    }
    let now=crate::probe::now_us();
    let jni=&mut e.hle.jni;
    let Some(t)=jni.tracks.get_mut(&id) else{
        if sig.ends_with('I'){return Int(INVALID_OPERATION)}
        panic!("invalid AudioTrack receiver for {name}")
    };
    t.tick(now);
    match (name,sig,args) {
        ("play","()V",[])=>{log("PCM play (offline)".into());t.play();Void}
        ("pause","()V",[])=>{t.pause();Void}
        ("stop","()V",[])=>{t.stop();Void}
        ("flush","()V",[])=>{t.flush();Void}
        ("getPlayState","()I",[])=>Int(t.state()),
        ("getSampleRate","()I",[])=>Int(t.rate()),
        ("getBufferSizeInFrames","()I",[])=>Int(t.frames()),
        ("getPlaybackHeadPosition","()I",[])=>Int(t.head()),
        ("write","([BII)I"|"([BIII)I",[Object(h),Int(off),Int(size),rest @ ..])=>{
            let blocking=match rest {[]|[Int(0)]=>true,[Int(1)]=>false,_=>return Int(BAD_VALUE)};
            if *h<super::HANDLE_BASE || *h%4!=0 {return Int(BAD_VALUE)}
            let index=((h-super::HANDLE_BASE)/4) as usize;
            let Some(Some(JObj::Bytes(b)))=jni.objs.get(index) else{return Int(BAD_VALUE)};
            let n=t.write(b,*off,*size,blocking);
            if t.writes<=3 {log(format!("PCM write requested={size} accepted={n} head={}",t.head()));}
            Int(n)
        }
        _=>panic!("unimplemented AudioTrack.{name}{sig}"),
    }
}
