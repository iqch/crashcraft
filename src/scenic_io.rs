//! Only the layer payload belongs to CrashCraft. UI Scenic owns the document tree.
use super::{kc,Layer,transform::Transform};
use kc::curves::{ControlPoint,Curve,NurbsPath,Point};
use scenic::{Error,Prim,Property,Result,Value};
use std::{collections::BTreeMap,str::FromStr};
use ui_scenic::scenic_io::ScenicData;

#[derive(Clone,Default,PartialEq)]
pub(crate) struct Geometry {
    pub curves:Vec<Curve>,
    pub stroke_caps:BTreeMap<u64,kc::StrokeCap>,
    pub exclude_from_export:bool,
    originals:BTreeMap<u64,std::sync::Arc<Prim>>,
}

fn invalid(key:&str)->Error {Error(format!("Invalid NURBS property: {key}"))}
fn get<'a>(p:&'a Prim,k:&str)->Option<&'a Value>{p.properties.get(k).map(|v|&v.value)}
fn parse<T:FromStr>(v:&Value,k:&str)->Result<T>{
    match v {Value::Atom(s)=>s.parse().map_err(|_|invalid(k)),_=>Err(invalid(k))}
}
fn field<T:FromStr>(p:&Prim,k:&str,base:T)->Result<T>{
    get(p,k).map(|v|parse(v,k)).unwrap_or(Ok(base))
}
fn list<T:FromStr>(p:&Prim,k:&str,base:Vec<T>)->Result<Vec<T>>{
    match get(p,k){
        None=>Ok(base),
        Some(Value::Array(a)|Value::Tuple(a))=>a.iter().map(|v|parse(v,k)).collect(),
        _=>Err(invalid(k)),
    }
}
fn rgb(p:&Prim,k:&str)->Result<[u8;3]>{
    list(p,k,vec![255;3])?.try_into().map_err(|_|invalid(k))
}
fn atom(n:impl ToString)->Value{Value::Atom(n.to_string())}
fn set(p:&mut Prim,k:&str,ty:&str,value:Value){
    p.properties.insert(k.into(),Property{type_name:ty.into(),value});
}
fn points(p:&Prim)->Result<Vec<[f64;2]>>{
    match get(p,"points"){
        Some(Value::Array(a))=>a.iter().map(|v|{
            if let Value::Tuple(t)=v && let [x,y]=t.as_slice(){return Ok([parse(x,"x")?,parse(y,"y")?])}
            Err(invalid("points"))
        }).collect(),
        Some(v @ Value::Call(..))=>Ok(scenic::Blob::from_value(v)?.points()?.into_iter().map(|p|p.map(f64::from)).collect()),
        _=>Err(invalid("points")),
    }
}
fn owned(p:&Prim)->bool{p.kind=="NURBS" && p.specifier=="def"}
impl ScenicData for Geometry {
    fn read_data(p:&Prim)->Result<Self>{
        let mut g=Self{exclude_from_export:!field(p,"renderable",true)?,..Default::default()};
        for q in p.children.iter().filter(|q|owned(q)){
            let id=field(q,"id",g.curves.len() as u64+1)?;
            if id==0 || id>i64::MAX as u64 || g.originals.insert(id,std::sync::Arc::new(q.clone())).is_some(){return Err(invalid("id"))}
            let xy=points(q)?;
            let weights=list(q,"weights",vec![1.0_f64;xy.len()])?;
            if xy.len()!=weights.len() || weights.iter().any(|w|!w.is_finite()||*w<=0.) || xy.iter().flatten().any(|v|!v.is_finite()){return Err(invalid("points/weights"))}
            let controls=xy.into_iter().zip(weights).map(|([x,y],w)|ControlPoint::new(Point::new(x,y),w)).collect();
            let path=NurbsPath::with_topology(controls,list(q,"corners",vec![])?,!field(q,"open",true)?).map_err(|_|invalid("topology"))?;
            let name=match get(q,"displayName"){Some(Value::String(s))=>s.clone(),_=>q.name.clone()};
            if !scenic::is_identifier(&name)||g.curves.iter().any(|c|c.name==name){return Err(invalid("name"));}
            let width=field(q,"width",5.0_f32)?;
            let opacity=field(q,"opacity",1.0_f32)?;
            if !width.is_finite() || width<0. || !(0.0..=1.).contains(&opacity){return Err(invalid("width/opacity"))}
            if let Some(v)=get(q,"cap"){
                let Value::String(s)=v else{return Err(invalid("cap"))};
                g.stroke_caps.insert(id,match s.as_str(){
                    "Butt"=>kc::StrokeCap::Butt,"Round"=>kc::StrokeCap::Round,"Square"=>kc::StrokeCap::Square,_=>return Err(invalid("cap"))
                });
            }
            g.curves.push(Curve{id,name,path,stroke:rgb(q,"stroke")?,fill:get(q,"fill").map(|_|rgb(q,"fill")).transpose()?,width,opacity,bind:None});
        }
        Ok(g)
    }
    fn write_data(&self,p:&mut Prim)->Result<()>{
        if p.kind=="Layer" && !p.properties.contains_key("kind"){set(p,"kind","token",Value::String("geo".into()));}
        set(p,"renderable","bool",atom(!self.exclude_from_export));
        p.children.retain(|q|!owned(q));
        let mut names=std::collections::HashSet::new();
        for c in &self.curves {
            if !scenic::is_identifier(&c.name)||!names.insert(&c.name){return Err(invalid("name"));}
            let mut q=self.originals.get(&c.id).map(|q|(**q).clone()).unwrap_or_else(||{
                let mut name=format!("Curve{}",c.id);
                while self.originals.values().map(|v|v.as_ref()).chain(p.children.iter()).any(|n|n.name==name){name.push('_');}
                Prim{specifier:"def".into(),kind:"NURBS".into(),name,..Default::default()}
            });
            set(&mut q,"id","uint64",atom(c.id));
            set(&mut q,"displayName","string",Value::String(c.name.clone()));
            set(&mut q,"open","bool",atom(!c.path.is_periodic()));
            let cv=c.path.controls();
            set(&mut q,"points","point2d[]",Value::Array(cv.iter().map(|v|Value::Tuple(vec![atom(v.position.x),atom(v.position.y)])).collect()));
            set(&mut q,"weights","double[]",Value::Array(cv.iter().map(|v|atom(v.weight)).collect()));
            set(&mut q,"corners","int[]",Value::Array(c.path.corners().iter().map(atom).collect()));
            set(&mut q,"stroke","uchar3",Value::Tuple(c.stroke.map(atom).to_vec()));
            if let Some(fill)=c.fill{set(&mut q,"fill","uchar3",Value::Tuple(fill.map(atom).to_vec()));}else{q.properties.remove("fill");}
            set(&mut q,"opacity","float",atom(c.opacity));
            set(&mut q,"width","float",atom(c.width));
            let cap=self.stroke_caps.get(&c.id).copied().unwrap_or_default();
            set(&mut q,"cap","token",Value::String(format!("{cap:?}")));
            p.children.push(q);
        }
        Ok(())
    }
}

fn channels(data:&Geometry)->BTreeMap<String,f32>{
    let mut result=BTreeMap::new();
    for mut c in data.curves.clone(){
        let id=c.id;
        c.visit_channels(|name,v|{result.insert(format!("curve/{id}/{name}"),*v);});
    }
    result
}
pub fn refresh(l:&mut Layer){
    let mut current=BTreeMap::new();
    for k in l.keys.values().rev(){current.extend(channels(&k.data));}
    let mut ids=std::collections::BTreeSet::new();
    for key in l.keys.values(){
        for c in &key.data.curves{
            if ids.insert(c.id){Transform::register(&mut l.animation,c);}
        }
    }
    let keep=|s:&String|!s.starts_with("curve/")||current.contains_key(s)||
        s.strip_prefix("curve/").and_then(|n|n.split_once("/transform/")).and_then(|(id,_)|id.parse::<u64>().ok()).is_some_and(|id|ids.contains(&id));
    l.animation.defaults.retain(|s,_|keep(s));
    l.animation.scalar_channels.retain(|s,c|keep(s)||!c.keys.is_empty());
    l.animation.defaults.extend(current);
}
// A channel with a custom easing curve samples the same pair of geometry keys.
// After the last key only channels explicitly set to Slope continue moving.
pub fn evaluate(l:&Layer,f:u32)->Geometry{
    let Some((&frame,k))=l.keys.range(..=f).next_back() else{return Geometry::default()};
    let mut g=k.data.clone();
    let next=l.keys.range((std::ops::Bound::Excluded(frame),std::ops::Bound::Unbounded)).next();
    let previous=l.keys.range(..frame).next_back();
    for c in &mut g.curves{
        let id=c.id;
        let prefix=format!("curve/{id}/");
        let mut values=BTreeMap::new();
        if let Some((&end,key))=next && k.tween && f>frame
            && let Some(b)=key.data.curves.iter().find(|b|b.id==id){
            let t=(f-frame) as f32/(end-frame) as f32;
            if k.motion.is_some(){
                for (name,ease) in &k.motion_channels{
                    if let Some(channel)=name.strip_prefix(&prefix){
                        let mut alt=c.clone();
                        alt.tween(b,ease.sample(t));
                        alt.visit_channels(|n,v|{if format!("{n}")==channel{values.insert(name.clone(),*v);}});
                    }
                }
            }
            c.tween(b,k.motion.map_or(t,|ease|ease.sample(t)));
        }else if next.is_none() && f>frame && let Some((&start,prev))=previous
            && prev.tween && prev.motion.is_some() && !prev.motion_channels.is_empty()
            && let Some(a)=prev.data.curves.iter().find(|a|a.id==id){
            let t=(f-frame) as f32/(frame-start) as f32;
            let mut a=a.clone();
            let mut slopes=BTreeMap::new();
            a.visit_channels(|name,v|{
                let key=format!("{prefix}{name}");
                if let Some(ease)=prev.motion_channels.get(&key)
                    && ease.1==ui_scenic::motion::PostExtrapolation::Slope{
                    slopes.insert(key,(*v,ease.end_slope()*t));
                }
            });
            c.visit_channels(|name,v|{
                if let Some((start,slope))=slopes.get(&format!("{prefix}{name}")){*v+=(*v-*start)* *slope;}
            });
        }
        if !values.is_empty() || !l.animation.scalar_channels.is_empty(){
            c.visit_channels(|name,v|{
                let key=format!("{prefix}{name}");
                if let Some(x)=l.animation.scalar_channels.get(&key).and_then(|s|s.sample(f)).or_else(||values.get(&key).copied()){*v=x;}
            });
        }
    }
    g
}
pub fn edit(l:&mut Layer,f:u32,old:&Geometry,mut data:Geometry){
    let before=channels(old);
    let after=channels(&data);
    for (name,value) in after{
        if before.get(&name)!=Some(&value) && let Some(ch)=l.animation.scalar_channels.get_mut(&name) {
            if !ch.keys.is_empty(){ch.keys.entry(f).or_insert_with(||ui_scenic::motion::ScalarKey::new(value)).value=value;}
            else if ch.constant.is_some(){ch.constant=Some(value);}
        }
    }
    data.stroke_caps.retain(|id,_|data.curves.iter().any(|c|c.id==*id));
    data.originals.retain(|id,_|data.curves.iter().any(|c|c.id==*id));
    let mut key=l.held(f).cloned().unwrap_or_else(||ui_scenic::Key::new(Geometry::default()));
    key.data=data;
    l.keys.insert(f,key);
    refresh(l);
}
pub fn geometry(layers:&[Layer],frame:u32,export:bool)->Vec<(usize,Curve)>{
    layers.iter().enumerate().rev().filter(|(_,l)|if export{l.keys.get(&1).is_some_and(|k|!k.data.exclude_from_export)}else{l.visible})
        .flat_map(|(i,l)|evaluate(l,frame).curves.into_iter().map(move |mut c|{
            Transform::at(&l.animation,&c,frame).apply(&mut c.path);
            (i,c)
        })).collect()
}

// Keep prim paths and animation IDs intact. Reserve valid labels before
// assigning replacements so an earlier legacy label cannot displace one.
fn upgrade_group(nodes: &mut [(u64, &mut Prim)]) {
    let mut used = BTreeMap::new();
    for valid in [true, false] {
        for (id, p) in nodes.iter_mut() {
            let old = match get(p, "displayName") {
                Some(Value::String(s)) => s.as_str(),
                _ => p.name.as_str(),
            };
            if scenic::is_identifier(old) != valid {
                continue;
            }
            let mut base = String::new();
            if old.starts_with(|c: char| c.is_ascii_digit()) {
                base.push('_');
            }
            for c in old.chars() {
                base.push(if c.is_ascii_alphanumeric() { c } else { '_' });
            }
            if base.is_empty() {
                base.clone_from(&p.name);
            }
            let mut label = base.clone();
            let mut suffix = 2;
            while used.get(&label).is_some_and(|owner| *owner != *id) {
                label = format!("{base}_{suffix}");
                suffix += 1;
            }
            used.insert(label.clone(), *id);
            if label != old {
                set(p, "displayName", "string", Value::String(label));
            }
        }
    }
}

fn named_children<'a>(parent: &'a mut Prim, kind: &str) -> Vec<(u64, &'a mut Prim)> {
    parent.children.iter_mut().filter(|p| p.specifier == "def" && p.kind == kind)
        .enumerate().map(|(i, p)| (i as u64, p)).collect()
}

pub(super) fn upgrade_names(source: &mut scenic::Document) -> Result<()> {
    let Some(root) = source.roots.iter_mut().find(|p| p.kind == "Document" && p.specifier == "def")
        else { return Ok(()) };
    let mut scenes = named_children(root, "Scene");
    upgrade_group(&mut scenes);
    for (_, scene) in scenes {
        let mut layers = named_children(scene, "Layer");
        upgrade_group(&mut layers);
        for (_, layer) in layers {
            let mut curves = Vec::new();
            let mut index = 0_u64;
            for child in &mut layer.children {
                if owned(child) {
                    index += 1;
                    curves.push((field(child, "id", index)?, child));
                } else if child.kind == "UiKey" {
                    for (i, curve) in child.children.iter_mut().filter(|p| owned(p)).enumerate() {
                        curves.push((field(curve, "id", i as u64 + 1)?, curve));
                    }
                }
            }
            upgrade_group(&mut curves);
        }
    }
    Ok(())
}
