//! A serialized desktop driver for Activity and Surface events.
//! Ordering and rendering policy are independent of the guest's JNI names.
use crate::bundle::Runtime;
use std::sync::atomic::{AtomicU64,Ordering};

#[derive(Copy,Clone,Debug,Eq,PartialEq)]
pub struct SurfaceId(u64);
static NEXT_SURFACE:AtomicU64=AtomicU64::new(1);

#[derive(Copy,Clone,Debug,Eq,PartialEq)]
pub enum Event {
    Create, Resume, Pause, Destroy,
    SurfaceCreated(SurfaceId),
    SurfaceChanged(SurfaceId,u32,u32),
    SurfaceDestroyed(SurfaceId),
    RenderFocus(SurfaceId,bool),
    Frame(SurfaceId),
}

#[cfg(any(compat_probe,compat_test))]
pub(crate) struct CreateScope {
    count:usize,
    process:Vec<usize>,
    first:bool,
}

#[cfg(any(compat_probe,compat_test))]
impl CreateScope {
    pub(crate) fn new(count:usize, mut process:Vec<usize>)->Result<Self,String>{
        process.sort_unstable();
        if process.len()>16 || process.iter().any(|&i|i>=count) || process.windows(2).any(|p|p[0]==p[1]){
            return Err("invalid process-scoped Create slots".into());
        }
        Ok(Self{count,process,first:true})
    }
    pub(crate) fn calls(&mut self)->impl Iterator<Item=usize>+'_ {
        let first=std::mem::replace(&mut self.first,false);
        (0..self.count).filter(move |i|first || self.process.binary_search(i).is_err())
    }
}

#[derive(Copy,Clone,Eq,PartialEq)]
enum State { Created, Running, SavingPause, Paused, SavingDestroy, Failed, Destroyed }

pub struct Activity<F> {
    runtime:Runtime,
    dispatch:F,
    state:State,
    surface:Option<(SurfaceId,u32,u32)>,
    pending_focus:[bool;2],
}
impl<F:FnMut(&mut Runtime,Event)->Result<(),String>> Activity<F> {
    pub fn create(mut runtime:Runtime,loads:&[&str],mut dispatch:F)->Result<Self,String>{
        runtime.start(loads)?;
        dispatch(&mut runtime,Event::Create)?;
        Ok(Self{runtime,dispatch,state:State::Created,surface:None,pending_focus:[false;2]})
    }
    fn check(&self)->Result<(),String>{
        match self.state {
            State::SavingPause=>Err("pause checkpoint pending".into()),
            State::SavingDestroy=>Err("destroy checkpoint pending".into()),
            State::Failed=>Err("activity callback or checkpoint failed".into()),
            State::Destroyed=>Err("activity already destroyed".into()),
            _=>Ok(()),
        }
    }
    fn send(&mut self,event:Event)->Result<(),String>{
        self.check()?;
        if let Err(e)=(self.dispatch)(&mut self.runtime,event) {
            self.state=State::Failed;
            return Err(format!("{event:?}: {e}"));
        }
        Ok(())
    }
    pub fn resume(&mut self)->Result<(),String>{
        self.check()?;
        if self.state!=State::Running {
            self.send(Event::Resume)?;
            self.state=State::Running;
        }
        Ok(())
    }
    pub fn pause(&mut self)->Result<(),String>{
        if self.state!=State::SavingPause {
            self.check()?;
            if self.state!=State::Running {return Ok(())}
            self.send(Event::Pause)?;
            self.state=State::SavingPause;
        }
        // Pause may have changed guest state. Retry just the pending commit.
        self.runtime.checkpoint()?;
        self.state=State::Paused;
        Ok(())
    }
    pub fn surface_created(&mut self)->Result<SurfaceId,String>{
        self.check()?;
        if self.surface.is_some(){return Err("surface still active".into());}
        let id=SurfaceId(NEXT_SURFACE.fetch_add(1,Ordering::Relaxed));
        self.send(Event::SurfaceCreated(id))?;
        self.surface=Some((id,0,0));
        Ok(id)
    }
    // A delayed event from a retired surface must not mutate the new one.
    pub fn surface_changed(&mut self,id:SurfaceId,w:u32,h:u32)->Result<bool,String>{
        self.check()?;
        if self.surface.map(|s|s.0)!=Some(id){return Ok(false);}
        if w==0 || h==0 || w>i32::MAX as u32 || h>i32::MAX as u32 {
            return Err("invalid surface extent".into());
        }
        if self.surface!=Some((id,w,h)){
            self.send(Event::SurfaceChanged(id,w,h))?;
            self.surface=Some((id,w,h));
        }
        Ok(true)
    }
    pub fn surface_destroyed(&mut self,id:SurfaceId)->Result<bool,String>{
        self.check()?;
        if self.surface.map(|s|s.0)!=Some(id){return Ok(false);}
        self.send(Event::SurfaceDestroyed(id))?;
        self.surface=None;
        Ok(true)
    }
    // These process-level focus flags survive surface replacement. Retired
    // surfaces cannot add requests or consume them by presenting a frame.
    pub fn request_render_focus(&mut self,id:SurfaceId,focused:bool)->Result<bool,String>{
        self.check()?;
        if self.surface.map(|s|s.0)!=Some(id){return Ok(false);}
        self.pending_focus[usize::from(focused)]=true;
        Ok(true)
    }
    pub fn frame(&mut self,id:SurfaceId)->Result<bool,String>{
        self.check()?;
        if self.state!=State::Running || !matches!(self.surface,Some((cur,w,h)) if cur==id && w>0 && h>0) {
            return Ok(false);
        }
        for (focused,pending) in [false,true].into_iter().zip(std::mem::take(&mut self.pending_focus)) {
            if pending {self.send(Event::RenderFocus(id,focused))?;}
        }
        self.runtime.begin_frame();
        self.send(Event::Frame(id))?;
        Ok(true)
    }
    fn retire(&mut self)->Result<(),String>{
        self.pause()?;
        if let Some((id,_,_))=self.surface {self.surface_destroyed(id)?;}
        self.send(Event::Destroy)?;
        self.state=State::Failed;
        Ok(())
    }
    // The application process and loaded libraries outlive the old window.
    // Failure in the interlude must never restart the renderer.
    pub fn recreate(&mut self,interlude:impl FnOnce()->Result<(),String>)->Result<(),String>{
        self.retire()?;
        interlude()?;
        (self.dispatch)(&mut self.runtime,Event::Create)?;
        self.state=State::Created;
        Ok(())
    }
    pub fn destroy(&mut self)->Result<(),String>{
        if self.state==State::Destroyed {return Ok(());}
        if self.state!=State::SavingDestroy {self.retire()?;}
        if let Err(e)=self.runtime.shutdown() {
            if self.runtime.shutdown_pending() {self.state=State::SavingDestroy;}
            return Err(e)
        }
        self.state=State::Destroyed;
        Ok(())
    }
}
