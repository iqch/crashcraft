use super::*;
impl Editor {
    pub(super) fn stage(&mut self,ui:&mut Ui){
        let (r,p)=ui.allocate_painter(ui.available_size().max(egui::Vec2::ZERO),Sense::click_and_drag());
        let p=p.with_clip_rect(r.rect.intersect(ui.clip_rect()));
        let size=vec2(self.doc.width as f32,self.doc.height as f32);
        let fit=(r.rect.width()/size.x).min(r.rect.height()/size.y)*0.93;
        let center=r.rect.center();
        if r.dragged_by(egui::PointerButton::Middle) {self.pan+=ui.input(|i|i.pointer.delta());}
        if let Some(pt)=r.hover_pos(){
            let old=self.zoom;
            self.zoom=(old*(ui.input(|i|i.smooth_scroll_delta.y)*0.002).exp()).clamp(0.1,20.);
            self.pan+=(pt-center-self.pan)*(1.-self.zoom/old);
        }
        let z=fit*self.zoom;
        if z<=0. {return}
        let origin=center+self.pan-size*(z*0.5);
        let screen=|v:V|origin+vec2(v.x,v.y)*z;
        let world=|pt:Pos2|V::new((pt.x-origin.x)/z,(pt.y-origin.y)/z);
        p.rect_filled(r.rect,0.,T.pasteboard);
        let stage=Rect::from_min_size(origin,size*z);
        p.rect_filled(stage.translate(vec2(3.,4.)),0.,T.stage_shadow);
        p.rect_filled(stage,0.,C::from_rgb(105,89,89));
        p.rect_stroke(stage,0.,Stroke::new(1.,T.stage_edge),egui::StrokeKind::Inside);
        p.text(r.rect.right_bottom()-vec2(6.,5.),egui::Align2::RIGHT_BOTTOM,format!("{:.0}%",z*100.),font(Type::Caption),T.text_dim);
        let mut curve_hit=None;
        self.native_stage(&mut curve_hit,ui,&r,&p,z,screen,world);
        if let Some((i,id))=curve_hit && i!=self.layer {let f=self.frame;
            self.reset_selection();
            self.layer=i;
            self.fx=false;
            self.native.owner=Some((self.scene,i,f));
            self.native.ids.push(id);
            if r.double_clicked() {self.native.edit=true;self.rest=true;}
            ui.ctx().request_repaint();
            return
        }
    }
}
