// Copy into a staged host and replace these two guest identifiers.
// ResourceSource and private storage come from the launcher.
use crate::{direct::Roots,platform::Platform,storage::{GameMount,Mounted,ResourceSource,SaveSlot}};
use std::path::Path;

pub fn mount(resources:ResourceSource<'_>, private_dir:&Path, slot:SaveSlot,
             services:Box<dyn Platform>)->Result<(Roots,Mounted),String>{
    GameMount {
        package:"org.synthetic.template",
        data_root:"/sdcard/vendor/template/",
        resources,
        slot,
    }.open(private_dir,services)
}
