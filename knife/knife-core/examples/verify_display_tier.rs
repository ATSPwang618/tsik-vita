//! Offline full-archive check using the production archive and tier parsers.
use anyhow::{Result,ensure};
use knife_core::format::{archive::{Archive,ArchiveLimits},compact};
use std::path::Path;
fn main()->Result<()> {
    let args:Vec<_>=std::env::args().collect();ensure!(args.len()==4,"before-dir after-dir archive");
    let old=Archive::open_file_with_limits(Path::new(&args[1]),&args[3],ArchiveLimits::VITA)?;
    let new=Archive::open_file_with_limits(Path::new(&args[2]),&args[3],ArchiveLimits::VITA)?;
    ensure!(old.entries().len()==new.entries().len(),"entry count");
    let mut changed=0usize;let mut total=0usize;
    for i in 0..old.entries().len() {
        ensure!(old.entries()[i].name==new.entries()[i].name,"entry identity");
        let a=old.read_bounded(i,32*1024*1024)?;
        let b=new.read_bounded(i,32*1024*1024)?;
        if a==b {continue;}
        ensure!(compact::is_compact(&a),"non-image changed at {i}");
        let low=compact::parse(&a)?;let end=compact::HEADER_SIZE+low.payload.len();
        ensure!(b.get(..end)==a.get(..end),"CPU fallback modified at {i}");
        let (high,complete)=compact::native_display(&b)?;
        ensure!(complete>end && high.size!=low.size,"missing higher tier at {i}");
        total+=high.payload.len();changed+=1;
    }
    println!("PASS {}: {changed} display tiers; {total} GXT bytes; exact CPU fallback",args[3]);
    Ok(())
}
