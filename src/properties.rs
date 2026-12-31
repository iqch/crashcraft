use super::*;
use theme::{section,Section,row};
impl Editor {
    pub(super) fn properties(&mut self,ui:&mut Ui){
        let s=&mut self.doc.scenes[self.scene];
        section(ui,"tool",Section::Rule,if self.native.build{"Build NURBS"}else if self.native.edit{"Edit NURBS"}else{"Selection tool"},None,|ui|{
            ui.small("N • Build   Shift+N • Edit   V • Select");
        });
        let last=s.layers.iter().flat_map(|l|l.keys.keys().chain(l.controls.keys()).chain(l.scalar_channels.values().flat_map(|c|c.keys.keys()))).copied().max().unwrap_or(1);
        {
            section(ui,"scene",Section::Band,"Document",None,|ui|{
                row(ui,"Scene",|ui|{ui.text_edit_singleline(&mut s.name);});
                row(ui,"Size",|ui|{
                    ui.add(crate::numeric_drag::DragValue::new(&mut self.doc.width).range(1..=32768).prefix("W "));
                    ui.add(crate::numeric_drag::DragValue::new(&mut self.doc.height).range(1..=32768).prefix("H "));
                });
                row(ui,"Length",|ui|{ui.add(crate::numeric_drag::DragValue::new(&mut s.frames).range(last..=100000).suffix(" fr"));});
                self.frame=self.frame.min(s.frames);
            });
        }
        let l=&mut s.layers[self.layer];
        let title=format!("{} (Geometry)",l.name);
        section(ui,"layer",Section::Rule,&title,None,|ui|{
            row(ui,"Name",|ui|{ui.text_edit_singleline(&mut l.name);});
            row(ui,"Layer colour",|ui|{
                let layer_colour=if self.fx{&mut l.fx_header_color}else{&mut l.header_color};
                let mut tint=layer_colour.unwrap_or([128,128,128]);
                if ui.color_edit_button_srgb(&mut tint).changed(){*layer_colour=Some(tint);}
                if ui.add_enabled(layer_colour.is_some(),egui::Button::new("Reset")).clicked(){*layer_colour=None;}
            });
            row(ui,"Layer controls",|ui|{
                let renderable=if self.fx{l.fx_renderable}else{l.renders()};
                if ui.selectable_label(renderable,"R").on_hover_text("Renderable").clicked(){
                    if self.fx{l.fx_renderable=!renderable;}else{l.renderable=Some(!renderable);}
                }
                if !self.fx && icon_button(ui,"Layer visibility",Some(l.visible),if l.visible{Icon::Eye}else{Icon::EyeOff}).clicked(){l.visible=!l.visible;}
                let locked=if self.fx{l.fx_locked}else{l.locked};
                if icon_button(ui,"Layer lock",Some(locked),if locked{Icon::Lock}else{Icon::Unlock}).clicked(){
                    if self.fx{l.fx_locked=!locked;}else{l.locked=!locked;}
                    self.timeline_drag=None;
                }
            });
        });
        if l.locked || !l.visible {ui.label("Show and unlock geometry to edit.");}else{self.native_properties(ui);}
    }
}
