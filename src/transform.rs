//! NURBS controls are local. Transformation channels belong to the layer animation.
use super::*;
use kc::curves::{Curve,NurbsPath,Point};
use ui_scenic::motion::ScalarKey;

const NAMES:[&str;7]=["position/x","position/y","rotation","scale/x","scale/y","pivot/x","pivot/y"];
fn channel(id:u64,i:usize)->String{format!("curve/{id}/transform/{}",NAMES[i])}

#[derive(Clone,Copy)]
pub(super) struct Transform([f32;7]);
impl Transform {
    fn initial(c:&Curve)->Self{
        let mut min=[f64::INFINITY;2];
        let mut max=[f64::NEG_INFINITY;2];
        for v in c.path.controls(){
            min[0]=min[0].min(v.position.x);max[0]=max[0].max(v.position.x);
            min[1]=min[1].min(v.position.y);max[1]=max[1].max(v.position.y);
        }
        let [x,y]=std::array::from_fn(|i|((min[i]+max[i])*0.5) as f32);
        Self([x,y,0.,1.,1.,x,y])
    }
    pub fn register(a:&mut ui_scenic::Animation,c:&Curve){
        for (i,v) in Self::initial(c).0.into_iter().enumerate(){
            a.defaults.entry(channel(c.id,i)).or_insert(v);
        }
    }
    pub fn at(a:&ui_scenic::Animation,c:&Curve,f:u32)->Self{
        let mut out=Self::initial(c);
        for (i,v) in out.0.iter_mut().enumerate(){
            if let Some(n)=a.sample(&channel(c.id,i),f){*v=n;}
        }
        out
    }
    pub fn duplicate(self,a:&mut ui_scenic::Animation,id:u64){
        for (i,v) in self.0.into_iter().enumerate(){a.defaults.insert(channel(id,i),v);}
    }
    fn write(self,old:Self,a:&mut ui_scenic::Animation,id:u64,f:u32){
        for (i,v) in self.0.into_iter().enumerate(){
            if !v.is_finite() || v==old.0[i]{continue}
            let name=channel(id,i);
            a.defaults.entry(name.clone()).or_insert(old.0[i]);
            let curve=a.scalar_channels.entry(name).or_default();
            curve.keys.entry(f).or_insert_with(||ScalarKey::new(v)).value=v;
        }
    }
    pub fn translate(mut self,a:&mut ui_scenic::Animation,id:u64,f:u32,d:egui::Vec2){
        let old=self;
        self.0[0]+=d.x;self.0[1]+=d.y;
        self.write(old,a,id,f);
    }
    pub fn local_delta(self,d:egui::Vec2)->[f64;2]{
        let [_,_,angle,sx,sy,_,_]=self.0;
        let (s,c)=angle.to_radians().sin_cos();
        let div=|v:f32,scale:f32|if scale.abs()<1e-8{0.}else{(v/scale) as f64};
        [div(c*d.x+s*d.y,sx),div(-s*d.x+c*d.y,sy)]
    }
    pub fn apply(self,path:&mut NurbsPath){
        let [x,y,angle,sx,sy,px,py]=self.0.map(f64::from);
        if x==px && y==py && angle==0. && sx==1. && sy==1.{return}
        let (s,c)=angle.to_radians().sin_cos();
        let mut pts=path.controls().to_vec();
        for v in &mut pts{
            let a=(v.position.x-px)*sx;let b=(v.position.y-py)*sy;
            v.position=Point::new(x+c*a-s*b,y+s*a+c*b);
        }
        if let Ok(result)=NurbsPath::with_topology(pts,path.corners().to_vec(),path.is_periodic()){*path=result;}
    }
    pub fn properties(ui:&mut Ui,l:&mut Layer,c:&Curve,f:u32){
        let old=Self::at(&l.animation,c,f);
        let mut v=old;
        let can_key=!l.locked && l.held(f).is_some_and(|k|k.tween && k.motion.is_some());
        let mut forced=Vec::new();
        ui.push_id(("transform",c.id),|ui|{
            ui.strong(format!("Transform · {}",c.id)).on_hover_text(format!("curve/{}/transform",c.id));
            ui.add_enabled_ui(!l.locked,|ui|{
                for (label,first,count,speed) in [("Position",0,2,0.5),("Rotation",2,1,0.25),("Scale",3,2,0.01),("Pivot",5,2,0.5)]{
                    ui.horizontal(|ui|{
                        ui.add_sized([60.,22.],egui::Label::new(label));
                        for i in first..first+count{
                            let name=channel(c.id,i);
                            let prefix=if count==1{""}else if i==first{"X "}else{"Y "};
                            let suffix=if count==1{"°"}else{""};
                            let state=property_state(l,f,std::iter::once(name.as_str()));
                            let r=ui_scenic::motion::property_widget(ui,state,|ui|ui.add(egui::DragValue::new(&mut v.0[i]).speed(speed).prefix(prefix).suffix(suffix).max_decimals(5))).on_hover_text(name);
                            if ui_scenic::motion::set_key_menu(&r,can_key){forced.push(i);}
                        }
                    });
                }
            });
        });
        if !l.locked{v.write(old,&mut l.animation,c.id,f);}
        for i in forced {let name=channel(c.id,i);l.animation.defaults.entry(name.clone()).or_insert(old.0[i]);ui_scenic::motion::set_property_key(l.animation.scalar_channels.entry(name).or_default(),f,v.0[i],false);}
    }
}

pub(super) fn property_state<'a>(l:&Layer,f:u32,names:impl IntoIterator<Item=&'a str>)->ui_scenic::motion::PropertyState {
    let motion=l.held(f).is_some_and(|k|k.tween && k.motion.is_some());
    names.into_iter().filter_map(|n|l.animation.scalar_channels.get(n)).map(|c|c.property_state(motion,f as f32)).max().unwrap_or_default()
}
