//! Geometry-only FFmpeg export.
use super::*;
use std::{io::{Read, Seek, SeekFrom}, process::{Command, Stdio}, sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering}, mpsc}};

pub(super) struct VideoJob {
    cancel:Arc<AtomicBool>, done:Arc<AtomicU32>, total:u32,
    result:mpsc::Receiver<Result<(),String>>, open_after:bool, path:PathBuf,
}
impl Drop for VideoJob {fn drop(&mut self){self.cancel.store(true,Ordering::Relaxed);}}
pub(super) struct VideoExport {
    open:bool, open_after:bool, quality:usize, scale_index:usize, first:u32, last:u32, executable:Option<PathBuf>, job:Option<VideoJob>,
}
impl Default for VideoExport {fn default()->Self{Self{open:false,open_after:true,quality:2,scale_index:0,first:0,last:0,executable:None,job:None}}}
const QUALITY:[(&str,usize,u32);4]=[("Draft",1,23),("Normal",2,18),("High",4,14),("Ultra",4,10)];
const DIVISORS:[usize;5]=[1,2,3,4,8];
fn video_size(doc:&Document,divisor:usize)->(usize,usize){
    let even=|n:usize| (n/divisor/2*2).max(2);
    (even(doc.size[0] as usize),even(doc.size[1] as usize))
}
impl Editor {
    pub(super) fn open_video(&mut self,doc:&Document) {
        self.video.first=1; self.video.last=doc.scenes[self.scene].frames; self.video.open=true;
    }
    pub(super) fn video_dialog(&mut self,doc:&Document,ctx:&egui::Context) {
        if let Some(job)=&self.video.job {
            match job.result.try_recv() {
                Ok(result)=>{self.status=match result {Ok(())=>{if job.open_after {match open_exported_video(&job.path){Ok(())=>"Video exported".into(),Err(e)=>format!("Video exported, but cannot open it: {e}")}}else{"Video exported".into()}},Err(e)=>e};self.video.job=None;}
                Err(mpsc::TryRecvError::Disconnected)=>{self.status="Video worker stopped unexpectedly".into();self.video.job=None;}
                Err(mpsc::TryRecvError::Empty)=>{}
            }
        }
        if let Some(job)=&self.video.job {
            egui::Modal::new(egui::Id::unique("video_progress")).show(ctx,|ui|{
                ui.heading("Exporting video");
                let done=job.done.load(Ordering::Relaxed);
                ui.add(egui::ProgressBar::new(done as f32/job.total as f32).text(format!("{done} / {}",job.total)));
                if ui.button("Cancel").clicked(){job.cancel.store(true,Ordering::Relaxed);}
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.video.open{return}
        let mut start=false;let mut close=false;
        let max=doc.scenes[self.scene].frames;self.video.first=self.video.first.clamp(1,max);
        egui::Modal::new(egui::Id::unique("video_options")).show(ctx,|ui|{
            ui.heading("Export video");
            ui.horizontal(|ui|{
                ui.label("Resolution scale");
                egui::ComboBox::from_id_salt("video_scale").selected_text(format!("1:{}",DIVISORS[self.video.scale_index])).show_ui(ui,|ui|{
                    for (i,d) in DIVISORS.iter().enumerate(){ui.selectable_value(&mut self.video.scale_index,i,format!("1:{d}"));}
                });
            });
            ui.horizontal(|ui|{
                ui.label("Render quality");
                egui::ComboBox::from_id_salt("video_quality").selected_text(QUALITY[self.video.quality].0).show_ui(ui,|ui|{
                    for (i,(name,_,_)) in QUALITY.iter().enumerate(){ui.selectable_value(&mut self.video.quality,i,*name);}
                });
            });
            let (w,h)=video_size(doc,DIVISORS[self.video.scale_index]);
            ui.label(format!("{w} × {h} · {} fps · MP4 / H.264",doc.fps.unwrap_or(24.0)));
            ui.horizontal(|ui|{ui.label("First frame");ui.add(egui::DragValue::new(&mut self.video.first).range(1..=max));});
            ui.horizontal(|ui|{ui.label("Last frame");ui.add(egui::DragValue::new(&mut self.video.last).range(self.video.first..=max));});
            self.video.last=self.video.last.clamp(self.video.first,max);
            ui.label(self.video.executable.as_ref().map_or("FFmpeg: automatic".into(),|p|p.display().to_string()));
            if ui.button("Locate FFmpeg…").clicked(){if let Some(p)=rfd::FileDialog::new().pick_file(){self.video.executable=Some(p);}}
            ui.checkbox(&mut self.video.open_after,"Open video after export");
            ui.horizontal(|ui|{start=ui.button("Export…").clicked();close=ui.button("Cancel").clicked();});
        });
        if close {self.video.open=false;}
        if start && let Some(path)=rfd::FileDialog::new().add_filter("MP4 video",&["mp4"]).set_file_name("scene.mp4").save_file(){
            let path=if path.extension().is_none(){path.with_extension("mp4")}else{path};
            let doc=(*doc).clone();let scene=self.scene;let first=self.video.first;let last=self.video.last;
            let executable=self.video.executable.clone().unwrap_or_else(||{
                let name=if cfg!(windows){"ffmpeg.exe"}else{"ffmpeg"};
                std::env::current_exe().ok().and_then(|p|p.parent().map(|d|d.join(name))).filter(|p|p.is_file()).unwrap_or_else(||PathBuf::from(name))
            });
            let cancel=Arc::new(AtomicBool::new(false));let done=Arc::new(AtomicU32::new(0));let (tx,result)=mpsc::channel();
            let c=cancel.clone();let d=done.clone();let divisor=DIVISORS[self.video.scale_index];let quality=self.video.quality;
            let job_path=path.clone();
            std::thread::spawn(move ||{let _=tx.send(export(&doc,scene,first,last,divisor,quality,&executable,&path,&c,&d));});
            self.video.job=Some(VideoJob{cancel,done,total:last-first+1,result,open_after:self.video.open_after,path:job_path});self.video.open=false;
        }
    }
}
fn open_exported_video(path:&std::path::Path)->std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd={let mut c=Command::new("rundll32.exe");c.arg("url.dll,FileProtocolHandler").arg(path);c};
    #[cfg(target_os="macos")]
    let mut cmd={let mut c=Command::new("open");c.arg(path);c};
    #[cfg(all(not(windows),not(target_os="macos")))]
    let mut cmd={let mut c=Command::new("xdg-open");c.arg(path);c};
    let mut child=cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move ||{let _=child.wait();});
    Ok(())
}
fn export(doc:&Document,scene:usize,first:u32,last:u32,divisor:usize,quality:usize,exe:&std::path::Path,path:&std::path::Path,cancel:&AtomicBool,done:&AtomicU32)->Result<(),String>{
    let (out_w,out_h)=video_size(doc,divisor);
    let (_,ssaa,crf)=QUALITY[quality];
    let (w,h)=(out_w*ssaa,out_h*ssaa);
    let scale=ssaa as f32/divisor as f32;
    if doc.size[0]==0 || doc.size[1]==0 || w.checked_mul(h).is_none_or(|n|n>134_217_728){return Err("Video dimensions exceed the export memory limit".into())}
    let parent=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let output=tempfile::Builder::new().suffix(".mp4").tempfile_in(parent).map_err(|e|e.to_string())?.into_temp_path();
    let output_path: &std::path::Path=output.as_ref();
    let mut errors=tempfile::tempfile().map_err(|e|e.to_string())?;
    let mut cmd=Command::new(exe);
    #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    cmd.args(["-hide_banner","-loglevel","error","-y","-f","rawvideo","-pixel_format","rgb24","-video_size",&format!("{w}x{h}"),"-framerate",&doc.fps.unwrap_or(24.0).to_string(),"-i","pipe:0","-an","-vf",&format!("scale={out_w}:{out_h}:flags=lanczos"),"-c:v","libx264","-crf",&crf.to_string(),"-preset","slow","-pix_fmt","yuv420p","-movflags","+faststart"])
        .arg(output_path).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::from(errors.try_clone().map_err(|e|e.to_string())?));
    let mut child=cmd.spawn().map_err(|e|format!("Cannot start FFmpeg: {e}. Use Locate FFmpeg in Export video."))?;
    let layers=&doc.scenes[scene].layers;
    let mut pixels=vec![0u8;w*h*3];
    let result=(||->Result<(),String>{
        let mut input=child.stdin.take().ok_or("FFmpeg stdin unavailable")?;
        for f in first..=last {
            if cancel.load(Ordering::Relaxed){return Err("Video export cancelled".into())}
            for px in pixels.chunks_exact_mut(3){px.copy_from_slice(&[105,89,89]);}
            for (layer_index,ref c) in scenic_io::geometry(layers,f,true) {let posed=&c.path;
                    let cap=if posed.is_periodic(){kc::StrokeCap::Round}else{layers[layer_index].keys.range(..=f).next_back().and_then(|(_,k)|k.data.stroke_caps.get(&c.id)).copied().unwrap_or_default()};
                    kc::curve_render::draw(c,posed,cap,scale,[0,0,w as i32,h as i32],|x,y,tile|{
                        for (dy,row) in tile.pixels.chunks_exact(tile.width as usize*4).enumerate(){
                            let start=((y as usize+dy)*w+x as usize)*3;
                            for (dst,src) in pixels[start..].chunks_exact_mut(3).zip(row.chunks_exact(4)){
                                for ch in 0..3 {dst[ch]=src[ch].saturating_add(((dst[ch] as u16*(255-src[3] as u16)+127)/255) as u8);}
                            }
                        }
                    }).map_err(|e|format!("{} · frame {f}: {e}",layers[layer_index].name))?;
            }
            input.write_all(&pixels).map_err(|e|format!("FFmpeg input: {e}"))?;
            done.store(f-first+1,Ordering::Relaxed);
        }
        Ok(())
    })();
    if result.is_err(){let _=child.kill();}
    let status=loop {
        if cancel.load(Ordering::Relaxed){let _=child.kill();let _=child.wait();return Err("Video export cancelled".into())}
        match child.try_wait(){Ok(Some(s))=>break s,Ok(None)=>std::thread::sleep(std::time::Duration::from_millis(30)),Err(e)=>{let _=child.kill();let _=child.wait();return Err(e.to_string())}}
    };
    if result.is_err() || !status.success(){let mut detail=String::new();let _=errors.seek(SeekFrom::Start(0));let _=errors.take(8192).read_to_string(&mut detail);return Err(format!("{}: {}",result.err().unwrap_or_else(||format!("FFmpeg exited with {status}")),detail));}
    output.persist(path).map_err(|e|e.to_string())?;Ok(())
}
