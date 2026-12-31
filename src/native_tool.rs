//! CrashCraft geometry editing.
use super::*;
use super::transform::Transform;
use kc::curves::*;
use crate::numeric_drag::DragValue;
#[derive(Default)]
pub(super) struct Native {
    pub build:bool,pub edit:bool, parameter:f64,draft:Vec<ControlPoint>,closed:bool,
    pub(super) ids:Vec<u64>,cv:Option<usize>,drag:Option<(Option<usize>,bool)>,
    pub(super) owner:Option<(usize,usize,u32)>,
}
fn cp(p:V,w:f64)->ControlPoint {ControlPoint::new(Point::new(p.x as f64,p.y as f64),w)}
#[derive(Clone)]
struct CurvePreview { path:NurbsPath, style:([u8;3],Option<[u8;3]>,f32,f32,kc::StrokeCap), scale:f32, pp:f32, clip:[i32;4], tiles:Vec<(Rect,egui::TextureHandle)> }
fn paint(p:&egui::Painter,pts:Vec<Pos2>,c:&Curve,path:&NurbsPath,z:f32,origin:Pos2,selected:bool,cap:kc::StrokeCap,id:egui::Id)->Result<(),String> {
    let pp=p.ctx().pixels_per_point();let scale=z*pp;
    let r=p.clip_rect().translate(-origin.to_vec2());
    let clip=[(r.left()*pp).floor() as i32,(r.top()*pp).floor() as i32,(r.right()*pp).ceil() as i32,(r.bottom()*pp).ceil() as i32];
    let style=(c.stroke,c.fill,c.width,c.opacity,cap);
    let old=p.ctx().data_mut(|d|d.get_temp::<CurvePreview>(id));
    let preview=if let Some(v)=old.filter(|v|v.path==*path && v.style==style && v.scale==scale && v.pp==pp && v.clip==clip){v}else{
        let mut tiles=Vec::new();
        kc::curve_render::draw(c,path,cap,scale,clip,|x,y,im|{
            let image=egui::ColorImage::from_rgba_premultiplied([im.width as usize,im.height as usize],&im.pixels);
            let texture=p.ctx().load_texture("NURBS coverage",image,egui::TextureOptions::LINEAR);
            tiles.push((Rect::from_min_size(pos2(x as f32/pp,y as f32/pp),vec2(im.width as f32/pp,im.height as f32/pp)),texture));
        })?;
        let v=CurvePreview{path:path.clone(),style,scale,pp,clip,tiles};p.ctx().data_mut(|d|d.insert_temp(id,v.clone()));v
    };
    if selected {p.add(egui::Shape::line(pts,Stroke::new(c.width*z+3.,T.selection)));}
    for (rect,texture) in &preview.tiles {p.image(texture.id(),rect.translate(origin.to_vec2()),Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),C::WHITE);}
    Ok(())
}
fn hit(pts:&[Pos2],m:Pos2,fill:bool,width:f32)->bool {
    let mut inside=false;
    for pair in pts.windows(2) {
        let (a,b)=(pair[0],pair[1]);
        let v=b-a;
        if m.distance(a+v*((m-a).dot(v)/v.length_sq().max(1e-6)).clamp(0.,1.))<width {return true}
        if fill && (a.y>m.y)!=(b.y>m.y) && m.x<a.x+(m.y-a.y)*v.x/v.y {inside=!inside}
    }
    inside
}
impl Native {
    pub(super) fn has_draft(&self)->bool {self.build && !self.draft.is_empty()}
}
impl Editor {
    pub(super) fn commit_draft_for_save(&self,doc:&mut Document)->Result<(),String>{
        let n=&self.native;
        if !n.has_draft(){return Ok(())}
        if n.draft.len()<2{return Err("Add a second point or cancel the curve".into())}
        let (si,li,f)=n.owner.ok_or("Missing draft owner")?;
        let scene=doc.scenes.get_mut(si).ok_or("Missing scene")?;
        let (id,name)=fresh(&scene.layers);
        let l=scene.layers.get_mut(li).ok_or("Missing layer")?;
        if l.locked{return Err("Unlock the geometry layer".into())}
        let path=NurbsPath::from_controls(n.draft.clone()).and_then(|v|v.with_periodic(n.closed && n.draft.len()>2)).map_err(|_|"Invalid curve")?;
        let old=scenic_io::evaluate(l,f);
        let mut k=old.clone();
        k.curves.push(Curve{id,name,path,stroke:[255;3],width:5.,fill:None,opacity:1.,bind:None});
        scenic_io::edit(l,f,&old,k);
        Ok(())
    }
    pub(super) fn native_properties(&mut self,ui:&mut Ui,layer:&mut Layer) {
        let n=&mut self.native;
        let mut k=scenic_io::evaluate(layer,self.frame);
        let old=k.clone();
        ui.heading("NURBS");
        if n.build {
            ui.checkbox(&mut n.closed,"Closed (C)");
            ui.label("Click to add • Del to undo point • Enter / Esc / RMB to finish");
            return
        }
        for c in &k.curves {
            if ui.selectable_label(n.ids.contains(&c.id),&c.name).clicked(){
                if ui.input(|i|i.modifiers.shift) {
                    if n.ids.contains(&c.id) {n.ids.retain(|&id|id!=c.id);}else{n.ids.push(c.id);}
                }else{n.ids=vec![c.id];}
                n.owner=Some((self.scene,self.layer,self.frame));
                n.cv=None;n.edit=true;self.next_tool=Some("edit");
            }
        }
        let Some(&id)=n.ids.last() else{ui.label("N  Build    •    Shift+N  Edit");return};
        let Some(c)=k.curves.iter_mut().find(|c|c.id==id) else{return};
        ui.separator();
        let others:Vec<_>=layer.keys.values().flat_map(|key|key.data.curves.iter()).filter(|v|v.id!=id).map(|v|v.name.clone()).collect();
        ui_scenic::identifier_edit(ui,&mut c.name,&others);
        Transform::properties(ui,layer,c,self.frame);
        let can_key=!layer.locked && layer.held(self.frame).is_some_and(|k|k.tween && k.motion.is_some());
        let mut forced=Vec::new();
        let mut closed=c.path.is_periodic();
        if ui.checkbox(&mut closed,"Closed").changed() && let Ok(path)=c.path.clone().with_periodic(closed){c.path=path;}
        ui.horizontal(|ui|{
            let width_id=ui.scope_id().with(("stroke_width",self.scene,self.layer,c.id));
            let mut stroke=c.width>0.;
            if ui.checkbox(&mut stroke,"Stroke").changed(){
                if stroke {c.width=ui.data(|d|d.get_temp::<f32>(width_id)).unwrap_or(5.).max(0.01);}
                else {ui.data_mut(|d|d.insert_temp(width_id,c.width));c.width=0.;}
            }
            ui.add_enabled_ui(stroke,|ui|{
                let mut probe=c.clone();probe.stroke=probe.stroke.map(|v|255-v);let state=style_state(layer,self.frame,c,&mut probe);let r=ui_scenic::motion::property_widget(ui,state,|ui|ui.color_edit_button_srgb(&mut c.stroke));if ui_scenic::motion::set_key_menu(&r,can_key){let mut probe=c.clone();probe.stroke=probe.stroke.map(|v|255-v);forced.extend(property_channels(c,&mut probe));}
                let mut probe=c.clone();probe.width+=1.;let state=style_state(layer,self.frame,c,&mut probe);let r=ui_scenic::motion::property_widget(ui,state,|ui|ui.add(DragValue::new(&mut c.width).speed(0.1).range(0.01..=500.).prefix("Width ")));if ui_scenic::motion::set_key_menu(&r,can_key){let mut probe=c.clone();probe.width+=1.;forced.extend(property_channels(c,&mut probe));}
            });
            let mut fill=c.fill.is_some();
            if ui.checkbox(&mut fill,"Fill").changed(){c.fill=fill.then_some([100,180,165]);}
            let mut probe=c.clone();probe.fill=probe.fill.map(|rgb|rgb.map(|v|255-v));let state=style_state(layer,self.frame,c,&mut probe);if let Some(f)=&mut c.fill {let r=ui_scenic::motion::property_widget(ui,state,|ui|ui.color_edit_button_srgb(f));if ui_scenic::motion::set_key_menu(&r,can_key){let mut probe=c.clone();probe.fill=probe.fill.map(|rgb|rgb.map(|v|255-v));forced.extend(property_channels(c,&mut probe));}}
        });
        if !closed && c.width>0. {
            let mut cap=k.stroke_caps.get(&id).copied().unwrap_or_default();let before=cap;
            ui.label("Stroke cap");
            egui::ComboBox::from_id_salt(("stroke_cap",id)).selected_text(format!("{cap:?}")).show_ui(ui,|ui|{
                for (label,value) in [("Butt",kc::StrokeCap::Butt),("Round",kc::StrokeCap::Round),("Square",kc::StrokeCap::Square)] {ui.selectable_value(&mut cap,value,label);}
            });
            if cap!=before{k.stroke_caps.insert(id,cap);}
        }
        let mut probe=c.clone();probe.opacity=if c.opacity>0.5{0.}else{1.};let state=style_state(layer,self.frame,c,&mut probe);let r=ui_scenic::motion::property_widget(ui,state,|ui|ui.add(egui::Slider::new(&mut c.opacity,0.0..=1.).text("Opacity")));if ui_scenic::motion::set_key_menu(&r,can_key){let mut probe=c.clone();probe.opacity=if c.opacity>0.5{0.}else{1.};forced.extend(property_channels(c,&mut probe));}
        ui.horizontal(|ui|{
            ui.add(DragValue::new(&mut n.parameter).range(0.001..=0.999).speed(0.002).prefix("u "));
            if ui.button("Insert CV").clicked() && let Ok(path)=c.path.insert_vertex(n.parameter){c.path=path;n.cv=None;}
        });
        if let Some(i)=n.cv && let Some(mut v)=c.path.controls().get(i).copied() {
            ui.label(format!("CV {}",i+1));
            let before=(v.position.x,v.position.y,v.weight);
            ui.horizontal(|ui|{
                ui.add(DragValue::new(&mut v.position.x).prefix("X "));
                ui.add(DragValue::new(&mut v.position.y).prefix("Y "));
            });
            ui.add(DragValue::new(&mut v.weight).speed(0.01).range(0.0001..=100000.).prefix("Weight "));
            if before!=(v.position.x,v.position.y,v.weight) && let Ok(path)=c.path.set_control(i,v){c.path=path;}
            let mut corners=c.path.corners().to_vec();
            let mut corner=corners.contains(&i);
            if ui.checkbox(&mut corner,"Corner").changed(){
                corners.retain(|&j|j!=i);
                if corner {corners.push(i);corners.sort_unstable();}
                if let Ok(path)=NurbsPath::with_topology(c.path.controls().to_vec(),corners,closed){c.path=path;}
            }
        }
        if ui.button("Delete selected curves").clicked(){k.curves.retain(|v|!n.ids.contains(&v.id));k.stroke_caps.retain(|id,_|!n.ids.contains(id));n.ids.clear();n.cv=None;}
        if k!=old {scenic_io::edit(layer,self.frame,&old,k);}
        for (name,value) in forced {ui_scenic::motion::set_property_key(layer.animation.scalar_channels.entry(name).or_default(),self.frame,value,false);}
    }
    pub(super) fn native_stage(&mut self,curve_hit:&mut Option<(usize,u64)>,layers:&mut [Layer],stage:&ui_scenic::Stage) {
        let r=&stage.response;
        let ctx=&r.ctx;
        let p=&stage.painter;
        let z=stage.scale;
        let screen=|v:V|stage.screen(pos2(v.x,v.y));
        let world=|pt:Pos2|{let v=stage.world(pt);V::new(v.x,v.y)};
        let n=&mut self.native;
        let f=self.frame;
        let mouse=if r.drag_started(){ctx.input(|i|i.pointer.press_origin())}else{r.interact_pointer_pos().or_else(||r.hover_pos())};
        let mut pick=None;
        let mut vertex=None;
        let select_curve=r.enabled() && r.clicked_by(egui::PointerButton::Primary)
            && !n.build && !n.edit;
        for (i,ref c) in scenic_io::geometry(layers,f,false) {let path=&c.path;
                let active=i==self.layer;
                let selected=active && n.ids.contains(&c.id);
                let pts:Vec<_>=sample(path).into_iter().map(&screen).collect();
                if (active || select_curve) && layers[i].visible && !layers[i].locked
                    && let Some(m)=mouse
                    && hit(&pts,m,c.fill.is_some() && path.is_periodic(),5.+c.width*z*0.5) {
                    if active {pick=Some(c.id);}
                    if select_curve {*curve_hit=Some((i,c.id));}
                }
                {let cap=if path.is_periodic(){kc::StrokeCap::Round}else{layers[i].keys.range(..=f).next_back().and_then(|(_,k)|k.data.stroke_caps.get(&c.id)).copied().unwrap_or_default()};if let Err(e)=paint(p,pts,c,path,z,screen(V::new(0.,0.)),selected,cap,egui::Id::unique(("cn_curve",self.scene,i,c.id))){self.status=e;}}
                if selected && n.edit {
                    let mut cage:Vec<_>=path.controls().iter().map(|v|screen(point(v))).collect();
                    if path.is_periodic() && !cage.is_empty(){cage.push(cage[0]);}
                    p.add(egui::Shape::line(cage,Stroke::new(1.,C::LIGHT_GRAY)));
                    for (j,v) in path.controls().iter().enumerate(){
                        let q=screen(point(v));
                        p.circle(q,4.,if n.cv==Some(j)&&n.ids.last()==Some(&c.id){ACCENT}else{C::WHITE},Stroke::new(1.,T.ink));
                        if mouse.is_some_and(|m|m.distance(q)<8.){vertex=Some((c.id,j));}
                    }
                }
        }
        if curve_hit.is_some_and(|(i,_)|i!=self.layer) {return}
        let mut names:std::collections::HashSet<String>=layers[self.layer].keys.values().flat_map(|k|k.data.curves.iter()).map(|c|c.name.clone()).collect();
        let (new_id,new_name)=fresh(layers);
        let l=&mut layers[self.layer];
        if l.locked || !l.visible{return}
        let mut k=scenic_io::evaluate(l,f);
        let old=k.clone();
        let key=|v|r.enabled() && !ctx.egui_wants_keyboard_input() && ctx.input(|i|i.key_pressed(v));
        let del=key(egui::Key::Delete)||key(egui::Key::Backspace);
        if n.build {
            if del {n.draft.pop();n.cv=None;}
            if r.drag_started_by(egui::PointerButton::Primary) && let Some(m)=mouse {
                n.cv=n.draft.iter().rposition(|v|screen(point(v)).distance(m)<8.);
            }
            if r.dragged_by(egui::PointerButton::Primary) && let Some(i)=n.cv && let Some(v)=n.draft.get_mut(i){
                let d=ctx.input(|i|i.pointer.delta());
                if ctx.input(|i|i.modifiers.ctrl){v.weight=(v.weight*(d.x/160.).exp() as f64).clamp(0.0001,100000.);}
                else {v.position.x+=(d.x/z) as f64;v.position.y+=(d.y/z) as f64;}
            }
            if !ctx.input(|i|i.modifiers.command) && key(egui::Key::C){n.closed=!n.closed;}
            if r.clicked() && let Some(m)=mouse {
                let v=world(m);
                if n.draft.last().is_none_or(|a|point(a)!=v){n.draft.push(cp(v,1.));}
            }
            let pts:Vec<_>=n.draft.iter().map(|v|screen(point(v))).collect();
            for &q in &pts {p.circle_filled(q,4.,ACCENT);}
            if pts.len()>1 {p.add(egui::Shape::line(pts,Stroke::new(1.,C::GRAY)));}
            let finish=r.secondary_clicked()||key(egui::Key::Enter)||key(egui::Key::Escape);
            if let Ok(path)=NurbsPath::from_controls(n.draft.clone()).and_then(|path|path.with_periodic(n.closed && n.draft.len()>2)) {
                p.add(egui::Shape::line(sample(&path).into_iter().map(&screen).collect(),Stroke::new(2.,C::WHITE)));
                if finish {
                    let id=new_id;
                    k.curves.push(Curve{id,name:new_name,path,stroke:[255;3],width:5.,fill:None,opacity:1.,bind:None});
                    n.ids=vec![id];n.edit=true;
                }
            }
            if finish {n.cv=None;n.draft.clear();n.build=false;self.next_tool=Some(if n.edit{"edit"}else{"select"});}
        } else {
            if r.clicked() || r.drag_started_by(egui::PointerButton::Primary){
                let id=vertex.map(|v|v.0).or(pick);
                n.cv=vertex.map(|v|v.1);
                let shift=ctx.input(|i|i.modifiers.shift);
                if let Some(id)=id {
                    if !shift && !n.ids.contains(&id){n.ids.clear();}
                    let had=n.ids.contains(&id);
                    n.ids.retain(|&j|j!=id);
                    if !shift || !had || vertex.is_some(){n.ids.push(id);}
                    if r.double_clicked(){n.edit=true;self.next_tool=Some("edit");}
                    if r.drag_started() {
                        let ctrl=ctx.input(|i|i.modifiers.ctrl);
                        if ctrl && n.cv.is_none(){
                            let mut next=new_id;
                            let mut copies=Vec::new();
                            for mut c in k.curves.iter().filter(|c|n.ids.contains(&c.id)).cloned(){
                                if let Some(cap)=k.stroke_caps.get(&c.id).copied(){k.stroke_caps.insert(next,cap);}
                                Transform::at(&l.animation,&c,f).duplicate(&mut l.animation,next);
                                c.id=next;next+=1;
                                let base=c.name.clone();let mut suffix=2;
                                loop {let candidate=format!("{base}_{suffix}");if names.insert(candidate.clone()){c.name=candidate;break}suffix+=1;}
                                copies.push(c);
                            }
                            n.ids=copies.iter().map(|c|c.id).collect();k.curves.extend(copies);
                        }
                        n.drag=Some((n.cv,ctrl));
                    }
                }else{n.ids.clear();}
            }
            if r.dragged_by(egui::PointerButton::Primary) && let Some((cv,ctrl))=n.drag {
                let d=ctx.input(|i|i.pointer.delta());
                for c in k.curves.iter_mut().filter(|v|n.ids.contains(&v.id)){
                    if cv.is_some() && n.ids.last()!=Some(&c.id){continue}
                    let transform=Transform::at(&l.animation,c,f);
                    if cv.is_none(){
                        transform.translate(&mut l.animation,c.id,f,d/z);
                        ctx.request_repaint();
                        continue
                    }
                    let [dx,dy]=transform.local_delta(d/z);
                    for j in 0..c.path.controls().len(){
                        if cv.is_some_and(|i|i!=j){continue}
                        let mut v=c.path.controls()[j];
                        if ctrl && cv.is_some(){v.weight=(v.weight*(d.x/160.).exp() as f64).clamp(0.0001,100000.);}
                        else {v.position.x+=dx;v.position.y+=dy;}
                        if let Ok(path)=c.path.set_control(j,v){c.path=path;}
                    }
                }
            }
            if !ctx.input(|i|i.pointer.primary_down()){n.drag=None;}
            if !ctx.input(|i|i.modifiers.command) && key(egui::Key::C) && n.edit {for c in k.curves.iter_mut().filter(|v|n.ids.contains(&v.id)){
                if let Ok(path)=c.path.clone().with_periodic(!c.path.is_periodic()){c.path=path;}
            }}
            if del {
                if let Some(j)=n.cv.take(){
                    if let Some(c)=k.curves.iter_mut().find(|v|Some(&v.id)==n.ids.last()) && j<c.path.controls().len() && c.path.controls().len()>2 {
                        let mut pts=c.path.controls().to_vec();pts.remove(j);
                        let corners=c.path.corners().iter().filter(|&&i|i!=j).map(|&i|if i>j{i-1}else{i}).collect();
                        if let Ok(path)=NurbsPath::with_topology(pts,corners,c.path.is_periodic()){c.path=path;}
                    }
                }else{k.curves.retain(|v|!n.ids.contains(&v.id));n.ids.clear();}
            }
        }
        if old!=k {scenic_io::edit(l,f,&old,k);ctx.request_repaint();}
    }
}

fn fresh(layers:&[Layer])->(u64,String){
    let curves=layers.iter().flat_map(|l|l.keys.values()).flat_map(|key|key.data.curves.iter());
    let animated=layers.iter().flat_map(|l|l.animation.scalar_channels.keys()).filter_map(|n|n.strip_prefix("curve/")?.split('/').next()?.parse::<u64>().ok()).filter(|&id|id<i64::MAX as u64);
    let mut id=curves.clone().map(|c|c.id).chain(animated).max().unwrap_or(0)+1;
    loop {
        let name=format!("NURBS_{id}");
        if !curves.clone().any(|c|c.name==name){return (id,name)}
        id+=1;
    }
}
impl Native{
    pub(super) fn sync(&mut self,owner:(usize,usize,u32),tool:&str){
        if !self.build && self.owner.is_some_and(|(s,l,_)|(s,l)==(owner.0,owner.1)) && self.owner!=Some(owner){
            self.owner=Some(owner);self.drag=None;self.cv=None;
        }
        if self.owner!=Some(owner){
            *self=Self{owner:Some(owner),parameter:0.5,closed:true,..Default::default()};
        }
        if self.build && tool!="build"{self.draft.clear();self.cv=None;}
        if !self.build && tool=="build"{self.ids.clear();self.cv=None;}
        self.build=tool=="build";
        self.edit=tool=="edit";
        if !self.edit && !self.build{self.cv=None;}
    }
}

fn property_channels(curve:&Curve,probe:&mut Curve)->Vec<(String,f32)> {
    let mut base=curve.clone();
    let mut values=std::collections::BTreeMap::new();
    base.visit_channels(|name,v|{values.insert(name.to_string(),*v);});
    let mut result=Vec::new();
    probe.visit_channels(|name,v|{if let Some(&value)=values.get(&name.to_string()) {if value!=*v {result.push((format!("curve/{}/{name}",curve.id),value));}}});
    result
}

fn style_state(layer:&Layer,f:u32,c:&Curve,probe:&mut Curve)->ui_scenic::motion::PropertyState {
    let names=property_channels(c,probe);
    super::transform::property_state(layer,f,names.iter().map(|(n,_)|n.as_str()))
}
