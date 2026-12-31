#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
use eframe::egui::{self,Color32 as C,Pos2,Rect,Stroke,Ui,pos2,vec2};
use crashcraft_core::{self as kc,Vec2 as V};
use std::{path::PathBuf,io::Write};
use ui_scenic::{numeric_drag,theme,icons,Mode,Extension,PropertyPane,Stage};
use theme::T;
mod recents;
mod native_tool;
mod transform;
mod scenic_io;
mod video;
use scenic_io::Geometry;

type Document=ui_scenic::Document<Geometry>;
type Layer=ui_scenic::Layer<Geometry>;
type Scene=ui_scenic::Scene<Geometry>;
type Workspace=ui_scenic::Workspace<Geometry>;
const ACCENT:C=C::from_rgb(72,221,190);
fn blank()->Document{Document::new("Untitled",[1920,1080],Some(24.0),Geometry::default())}

fn main()->eframe::Result<()> {
    let icon=image::load_from_memory(include_bytes!("../assets/app-icon/crashcraft-512.png")).expect("embedded application icon").into_rgba8();
    let (width,height)=icon.dimensions();
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_icon(egui::IconData{rgba:icon.into_raw(),width,height}).with_inner_size([1350.,850.]).with_min_inner_size([880.,610.]),..Default::default()};
    eframe::run_native("CrashCraft",options,Box::new(|cc|{
        let ctx=&cc.egui_ctx;
        theme::restyle(ctx,T);
        egui_extras::install_image_loaders(ctx);
        let mut workspace=Workspace::new(Mode::Mdi);
        workspace.motion_editor=true;
        workspace.tween_policy=ui_scenic::TweenPolicy::ClassicAndMotion;
        let mut editor=Editor{recents:recents::load(),..Default::default()};
        let dir=std::env::var_os("CRASHCRAFT_ICONS_DIR").map(PathBuf::from).unwrap_or_else(||PathBuf::from("assets/icons"));
        for (id,label,name,bytes) in [
            ("build","Build NURBS (N)","nurbs",include_bytes!("../assets/icons/nurbs.svg").as_slice()),
            ("edit","Edit NURBS (Shift+N)","nurbs-edit",include_bytes!("../assets/icons/nurbs-edit.svg").as_slice())
        ]{
            if let Err(e)=icons::load(ctx,name,dir.join(format!("{name}.svg"))).or_else(|_|icons::register(ctx,name,bytes)){editor.status=e;}
            workspace.add_tool(id,label,name);
        }
        editor.recents.retain(|p|p.extension().is_some_and(|e|e.eq_ignore_ascii_case("scenic")));
        editor.pending=std::env::args_os().skip(1).find(|s|!s.is_empty() && !s.to_string_lossy().starts_with('-'))
            .map(PathBuf::from).or_else(||editor.recents.iter().find(|p|p.is_file()).cloned()).map(Pending::Open);
        let mut initial=blank();
        if let Some(Pending::Open(path))=editor.pending.take(){
            match load(&path){
                Ok(mut doc)=>{
                    if let Some(name)=path.file_name(){doc.title=name.to_string_lossy().into_owned();}
                    editor.path=Some(std::path::absolute(&path).unwrap_or(path));
                    editor.remember_file();initial=doc;
                }
                Err(e)=>editor.status=format!("Open failed: {e}"),
            }
        }
        let _=workspace.open(initial);
        Ok(Box::new(App{workspace,editors:vec![editor],serial:1,quitting:false,approved:Vec::new()}))
    }))
}

struct App{workspace:Workspace,editors:Vec<Editor>,serial:u64,quitting:bool,approved:Vec<usize>}
enum Pending{Quit,Close,New,Open(PathBuf)}
#[derive(Default)]
struct Editor{
    other_paths:Vec<PathBuf>,video:video::VideoExport,recents:Vec<PathBuf>,path:Option<PathBuf>,
    pending:Option<Pending>,allow_close:bool,status:String,dirty:bool,
    native:native_tool::Native,scene:usize,layer:usize,frame:u32,
    next_tool:Option<&'static str>,save_as:Option<bool>,history:Option<bool>,
    undo:Vec<Document>,redo:Vec<Document>,group:bool,
}

impl Extension<Geometry> for Editor {
    fn new_layer(&mut self)->Geometry{Geometry::default()}
    fn close(&mut self,_:&Document)->bool{self.pending=Some(Pending::Close);false}
    fn menu(&mut self,ui:&mut Ui,w:&mut Workspace){
        let Some(tab)=w.active() else{return};
        self.scene=tab.scene;
        self.layer=tab.layer;
        self.frame=tab.frame;
        if ui.is_enabled() && self.pending.is_none(){
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::N)){self.pending=Some(Pending::New);}
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::W)){self.pending=Some(Pending::Close);}
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::O)){self.pending=rfd::FileDialog::new().add_filter("Scenic",&["scenic"]).pick_file().map(Pending::Open);}
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::S)){self.save_as=Some(false);}
            if !ui.ctx().egui_wants_keyboard_input(){
                if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::Z)){self.history=Some(false);}
                if ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::Y)){self.history=Some(true);}
                if ui.input(|i|!i.modifiers.command && i.key_pressed(egui::Key::N)){
                    tab.tool=(if ui.input(|i|i.modifiers.shift){"edit"}else{"build"}).into();
                }
            }
        }
        self.native.sync((tab.scene,tab.layer,tab.frame),&tab.tool);
        ui.menu_button("File",|ui|{
            if ui.button("New").clicked(){ui.close();self.pending=Some(Pending::New);}
            if ui.button("Open…").clicked(){
                ui.close();
                self.pending=rfd::FileDialog::new().add_filter("Scenic",&["scenic"]).pick_file().map(Pending::Open);
            }
            self.recent_menu(ui);
            ui.separator();
            if ui.button("Save").clicked(){ui.close();self.save_as=Some(false);}
            if ui.button("Save as…").clicked(){ui.close();self.save_as=Some(true);}
            if ui.add_enabled(tab.document.fps.is_some(),egui::Button::new("Export video…")).clicked(){self.open_video(&tab.document);ui.close();}
            ui.separator();
            if ui.button("Close").clicked(){ui.close();self.pending=Some(Pending::Close);}
            if ui.button("Exit").clicked(){ui.close();self.pending=Some(Pending::Quit);}
        });
        ui.menu_button("Edit",|ui|{
            if ui.add_enabled(!self.undo.is_empty(),egui::Button::new("Undo")).clicked(){self.history=Some(false);ui.close();}
            if ui.add_enabled(!self.redo.is_empty(),egui::Button::new("Redo")).clicked(){self.history=Some(true);ui.close();}
        });
        if !self.status.is_empty(){ui.label(egui::RichText::new(self.status.chars().take(60).collect::<String>()).small()).on_hover_text(&self.status);}
    }
    fn properties(&mut self,p:&mut PropertyPane<'_>,l:&mut Layer,f:u32){
        self.frame=f;
        if let Some(first)=l.keys.get_mut(&1){
            let mut enabled=!first.data.exclude_from_export;
            if p.ui.checkbox(&mut enabled,"Render in video").changed(){first.data.exclude_from_export=!enabled;}
        }
        p.section("cr.geometry","Geometry",|ui|self.native_properties(ui,l));
    }
    fn stage(&mut self,s:&Stage,scene:&mut Scene,active:&mut usize,f:u32,tool:&str){
        self.layer=*active;
        self.frame=f;
        self.native.sync((self.scene,*active,f),tool);
        let mut hit=None;
        self.native_stage(&mut hit,&mut scene.layers,s);
        if let Some((index,id))=hit && index!=*active {
            *active=index;
            self.layer=index;
            self.native.sync((self.scene,index,f),tool);
            self.native.ids=vec![id];
            if s.response.double_clicked(){self.next_tool=Some("edit");}
            s.response.ctx.request_repaint();
        }
    }
}

fn load(path:&std::path::Path)->Result<Document,String>{
    let text=std::fs::read_to_string(path).map_err(|e|e.to_string())?;
    let mut source=scenic::parse(&text).map_err(|e|e.to_string())?;
    scenic_io::upgrade_names(&mut source).map_err(|e|e.to_string())?;
    let mut doc=Document::from_scenic(source).map_err(|e|e.to_string())?;
    if doc.size.iter().any(|&x|x==0 || x>100000) || doc.scenes.is_empty(){return Err("Invalid stage or missing scene".into())}
    for scene in &mut doc.scenes {
        for l in &mut scene.layers{
            if l.keys.keys().chain(l.animation.scalar_channels.values().flat_map(|c|c.keys.keys())).any(|&f|f==0){return Err("Key before frame 1".into())}
            scenic_io::refresh(l);
        }
        if scene.layers.is_empty(){scene.layers.push(Layer::new("Geometry",Geometry::default()));}
    }
    Ok(doc)
}

impl Editor{
    fn save(&mut self,doc:&mut Document,as_new:bool)->bool{
        let Some(mut path)=self.path.clone().filter(|_|!as_new).or_else(||rfd::FileDialog::new().add_filter("Scenic",&["scenic"]).set_file_name("Scene.scenic").save_file()) else{return false};
        if path.extension().is_none_or(|e|!e.eq_ignore_ascii_case("scenic")){path.set_extension("scenic");}
        if self.other_paths.iter().any(|p|p==&path || (cfg!(windows)&&p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))){
            self.status="Save failed: this file is open in another tab".into();return false
        }
        let write=||->Result<Document,Box<dyn std::error::Error>>{
            let mut saved=doc.clone();
            self.commit_draft_for_save(&mut saved)?;
            if let Some(name)=path.file_name(){saved.title=name.to_string_lossy().into_owned();}
            let text=saved.commit_scenic()?;
            let mut tmp=tempfile::NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
            tmp.write_all(text.as_bytes())?;
            tmp.flush()?;tmp.as_file().sync_all()?;tmp.persist(&path)?;
            Ok(saved)
        };
        match write(){
            Ok(saved)=>{
                if self.native.has_draft(){self.undo.push(doc.clone());self.redo.clear();self.native=Default::default();}
                *doc=saved;self.path=Some(path);self.dirty=false;self.status="Saved".into();self.remember_file();true
            }
            Err(e)=>{self.status=format!("Save failed ({}): {e}",path.display());false}
        }
    }
    fn needs_save(&self)->bool{self.dirty||self.native.has_draft()}
    fn consent(&mut self,ctx:&egui::Context,doc:&mut Document)->Option<bool>{
        if self.dirty || self.native.has_draft(){
            let (mut save,mut discard,mut cancel)=(false,false,false);
            egui::Modal::new(egui::Id::unique("cr.unsaved")).show(ctx,|ui|{
                ui.heading(format!("Save changes to {}?",doc.title));
                ui.horizontal(|ui|{
                    save=ui.button("Save").clicked();
                    discard=ui.button("Discard").clicked();
                    cancel=ui.button("Cancel").clicked();
                });
            });
            if cancel || ctx.input(|i|i.key_pressed(egui::Key::Escape)){return Some(false)}
            if save{return Some(self.save(doc,false))}
            if !discard{return None}
        }
        Some(true)
    }
}

impl App{
    fn activate(&mut self,index:usize){
        let old=self.workspace.active_index();
        if old!=index && self.workspace.activate(index){
            let recents=self.editors[old].recents.clone();self.editors[index].recents=recents;
        }
    }
    fn add(&mut self,doc:Document,path:Option<PathBuf>,recents:Vec<PathBuf>){
        if self.workspace.open(doc).is_ok(){
            let mut editor=Editor{path,recents,..Default::default()};
            editor.remember_file();
            self.editors.push(editor);
        }
    }
    fn commands(&mut self,ctx:&egui::Context){
        let index=self.workspace.active_index();
        if self.quitting{
            let next=self.editors.iter().enumerate().find(|(i,e)|e.needs_save()&&!self.approved.contains(i)).map(|(i,_)|i);
            let Some(next)=next else{
                self.editors[index].allow_close=true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return
            };
            if next!=index{self.activate(next);ctx.request_repaint();return}
            match self.editors[index].consent(ctx,&mut self.workspace.active().unwrap().document){
                None=>return,
                Some(true)=>self.approved.push(index),
                Some(false)=>{self.quitting=false;self.approved.clear();}
            }
            ctx.request_repaint();
            return
        }
        let Some(command)=self.editors[index].pending.take() else{return};
        let recents=self.editors[index].recents.clone();
        match command{
            Pending::Quit=>{self.quitting=true;self.approved.clear();}
            Pending::New=>{
                self.serial+=1;
                let mut doc=blank();
                doc.title=format!("Untitled {}",self.serial);
                self.add(doc,None,recents);
            }
            Pending::Open(path)=>{
                let path=std::path::absolute(&path).unwrap_or(path);
                if let Some(i)=self.editors.iter().position(|e|e.path.as_ref().is_some_and(|p|p==&path || (cfg!(windows)&&p.as_os_str().eq_ignore_ascii_case(path.as_os_str())))){
                    self.activate(i);
                }else{
                    match load(&path){
                        Ok(mut doc)=>{
                            if let Some(name)=path.file_name(){doc.title=name.to_string_lossy().into_owned();}
                            self.add(doc,Some(path),recents);
                        }
                        Err(e)=>self.editors[index].status=format!("Open failed: {e}"),
                    }
                }
            }
            Pending::Close=>{
                match self.editors[index].consent(ctx,&mut self.workspace.active().unwrap().document){
                    None=>{self.editors[index].pending=Some(Pending::Close);return}
                    Some(false)=>return,
                    Some(true)=>{}
                }
                let _=self.workspace.close_active();
                let recents=self.editors.remove(index).recents;
                if self.editors.is_empty(){self.add(blank(),None,recents);}
                else{self.editors[self.workspace.active_index()].recents=recents;}
            }
        }
        ctx.request_repaint();
    }
}

// Ignore viewport, selection and playback changes when recording edits.
fn same(a:&Document,b:&Document)->bool{
    a.size==b.size && a.fps==b.fps && a.title==b.title && a.scenes.len()==b.scenes.len()
    && a.scenes.iter().zip(&b.scenes).all(|(s,t)|{
        s.name==t.name && s.frames==t.frames && s.layers.len()==t.layers.len()
        && s.layers.iter().zip(&t.layers).all(|(l,r)|{
            l.name==r.name && l.visible==r.visible && l.locked==r.locked
            && l.animation.defaults==r.animation.defaults && l.animation.scalar_channels==r.animation.scalar_channels
            && l.keys.len()==r.keys.len() && l.keys.iter().all(|(f,k)|r.keys.get(f).is_some_and(|v|
                v.data==k.data && v.tween==k.tween && v.motion==k.motion && v.motion_channels==k.motion_channels))
        })
    })
}
impl eframe::App for App{
    fn raw_input_hook(&mut self,ctx:&egui::Context,raw:&mut egui::RawInput){numeric_drag::raw_input(ctx,raw);}
    fn ui(&mut self,ui:&mut Ui,_:&mut eframe::Frame){
        let ctx=ui.ctx().clone();
        let w=&mut self.workspace;
        let index=w.active_index();
        let paths=self.editors.iter().enumerate().filter(|(i,_)|*i!=index).filter_map(|(_,e)|e.path.clone()).collect();
        let e=&mut self.editors[index];
        e.other_paths=paths;
        if e.allow_close{return}
        if ctx.input(|i|i.viewport().close_requested()){
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            e.pending=Some(Pending::Quit);
        }
        let previous=e.scene;
        let before=w.active().unwrap().document.clone();
        w.show(ui,e);
        if w.active_index()!=index{
            let target=w.active_index();
            let recents=e.recents.clone();
            let pending=e.pending.take();
            self.editors[target].recents=recents;
            self.editors[target].pending=pending;
            ctx.request_repaint();
            return
        }
        let t=w.active().unwrap();
        e.scene=t.scene;e.layer=t.layer;e.frame=t.frame;
        if previous!=t.scene || before.scenes.len()!=t.document.scenes.len(){
            e.native=Default::default();
        }
        if let Some(tool)=e.next_tool.take(){t.tool=tool.into();ctx.request_repaint();}
        let down=ctx.input(|i|i.pointer.primary_down());
        // Timeline operations may add/remove keys without passing through the tool.
        if let (Some(old),Some(scene))=(before.scenes.get(t.scene),t.document.scenes.get_mut(t.scene)){
            for (l,prior) in scene.layers.iter_mut().zip(&old.layers){
                if l.keys.len()!=prior.keys.len(){scenic_io::refresh(l);}
            }
        }
        if !same(&before,&t.document){
            if !e.group{
                if e.undo.len()>=64{e.undo.remove(0);}
                e.undo.push(before);
            }
            e.group=down;e.redo.clear();e.dirty=true;e.status.clear();ctx.request_repaint();
        }
        if !down{e.group=false;}
        if let Some(redo)=e.history.take(){
            let (src,dst)=if redo{(&mut e.redo,&mut e.undo)}else{(&mut e.undo,&mut e.redo)};
            if let Some(doc)=src.pop(){
                dst.push(std::mem::replace(&mut t.document,doc));
                t.scene=t.scene.min(t.document.scenes.len()-1);
                let s=&t.document.scenes[t.scene];t.layer=t.layer.min(s.layers.len()-1);t.frame=t.frame.min(s.frames);
                e.scene=t.scene;e.native=Default::default();e.dirty=true;ctx.request_repaint();
            }
        }
        if let Some(as_new)=e.save_as.take(){e.save(&mut t.document,as_new);ctx.request_repaint();}
        e.video_dialog(&t.document,&ctx);

        let file=e.path.as_ref().and_then(|p|p.file_name()).and_then(|p|p.to_str()).unwrap_or("Untitled");
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("CrashCraft   /   {file}{}   [{} | {}]",if e.dirty||e.native.has_draft(){" *"}else{""},include_str!("../REVISION").trim(),ui_scenic::REVISION.trim())));
        self.commands(&ctx);
    }
}
