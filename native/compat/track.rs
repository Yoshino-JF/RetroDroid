//! JNI streaming adapter. Keep the guest clock independent of the optional
//! Android audio callback, including when the Android device is disconnected.
use super::{ArgSrc,JObj,VaArgs,METHOD_BASE,read_args,parse_sig};
use crate::{Emu,pcm::{minimum,Track,BAD_VALUE,INVALID_OPERATION},platform::JValue::{self,*}};
pub const CLASS:&str="android/media/AudioTrack";
#[cfg(compat_probe)]
fn log(s:String){crate::probe::emit(&s)}
#[cfg(art_loader)]
fn log(s:String){crate::art_loader::audio_log(&s)}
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
    #[cfg(art_loader)]
    crate::art_loader::audio_open(id,*hz,*mask,*format);
    id
}
#[cfg(art_loader)]
impl super::Jni {
    pub(crate) fn playing_audio(&self)->bool {
        self.tracks.values().any(|track|track.state()==3)
    }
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
                #[cfg(art_loader)]
                crate::art_loader::audio_control(id,5);
                log(format!("PCM release writes={} accepted={}",t.writes,t.accepted));
            }
            return Void
        }
        ("getState","()I",[])=>return Int(e.hle.jni.tracks.contains_key(&id) as i32),
        _=>()
    }
    #[cfg(compat_probe)]
    let now=crate::probe::now_us();
    #[cfg(art_loader)]
    let now=(e.plat.now_ms()*1000.) as u64;
    let jni=&mut e.hle.jni;
    let Some(t)=jni.tracks.get_mut(&id) else{
        if sig.ends_with('I'){return Int(INVALID_OPERATION)}
        panic!("invalid AudioTrack receiver for {name}")
    };
    t.tick(now);
    #[cfg(art_loader)]
    if sig=="()V" {
        let action=match name {"play"=>1,"pause"=>2,"stop"=>3,"flush" if t.state()!=3=>4,_=>0};
        if action!=0 {crate::art_loader::audio_control(id,action);}
    }
    match (name,sig,args) {
        ("play","()V",[])=>{
            #[cfg(compat_probe)]
            log("PCM play (offline)".into());
            #[cfg(art_loader)]
            log("PCM play".into());
            t.play();Void
        }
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
            let wait=t.wait_us(now);
            // Virtual AudioTrack and the device consume the same PCM concurrently.
            // Pace only blocking worker writes, without adding the two delays.
            #[cfg(art_loader)]
            let wait=if n>0 {
                let output_wait=crate::art_loader::audio_write(id,&b[*off as usize..*off as usize+n as usize]);
                if t.state()==3 {wait.max(output_wait)} else {wait}
            }else{wait};
            #[cfg(compat_probe)]
            let paced=crate::probe::PACE_AUDIO.with(|v|v.get());
            #[cfg(art_loader)]
            let paced=true;
            let defer=blocking && n>0 && wait>0 && e.hle.threads.cur!=0 && paced;
            if defer {jni.audio_wait=wait;}
            if t.writes<=3 {log(format!("PCM write requested={size} accepted={n} head={} wait_us={wait} deferred={defer}",t.head()));}
            Int(n)
        }
        _=>panic!("unimplemented AudioTrack.{name}{sig}"),
    }
}
