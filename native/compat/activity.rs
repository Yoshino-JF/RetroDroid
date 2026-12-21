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
    Frame(SurfaceId),
}

#[derive(Copy,Clone,Eq,PartialEq)]
enum State { Created, Running, Paused, Failed, Destroyed }

pub struct Activity<F> {
    runtime:Runtime,
    dispatch:F,
    state:State,
    surface:Option<(SurfaceId,u32,u32)>,
}
impl<F:FnMut(&mut Runtime,Event)->Result<(),String>> Activity<F> {
    pub fn create(mut runtime:Runtime,loads:&[&str],mut dispatch:F)->Result<Self,String>{
        runtime.start(loads)?;
        dispatch(&mut runtime,Event::Create)?;
        Ok(Self{runtime,dispatch,state:State::Created,surface:None})
    }
    fn check(&self)->Result<(),String>{
        match self.state {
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
        self.check()?;
        if self.state==State::Running {
            self.send(Event::Pause)?;
            self.state=State::Failed;
            self.runtime.checkpoint()?;
            self.state=State::Paused;
        }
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
    pub fn frame(&mut self,id:SurfaceId)->Result<bool,String>{
        self.check()?;
        if self.state!=State::Running || !matches!(self.surface,Some((cur,w,h)) if cur==id && w>0 && h>0) {
            return Ok(false);
        }
        self.runtime.begin_frame();
        self.send(Event::Frame(id))?;
        Ok(true)
    }
    pub fn destroy(&mut self)->Result<(),String>{
        if self.state==State::Destroyed {return Ok(());}
        self.pause()?;
        if let Some((id,_,_))=self.surface {self.surface_destroyed(id)?;}
        self.send(Event::Destroy)?;
        self.state=State::Failed;
        self.runtime.shutdown()?;
        self.state=State::Destroyed;
        Ok(())
    }
}
