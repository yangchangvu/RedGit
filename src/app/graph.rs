//! Draw only the two half-edges touching a visible row. Adjacent rows share
//! the same curve, so selection backgrounds and virtual scrolling clip cleanly.
use super::*;

fn color(id: usize) -> Color32 {
    rgb([0xf39a16, 0x398be1, 0x8c59c8, 0x15a07a, 0xda496b, 0x5b91ae, 0xc69432][id % 7])
}

fn edge(paint: &Painter, a: Pos2, b: Pos2, split: bool, join: bool, ink: Color32) {
    let stroke = Stroke::new(1.25_f32, ink);
    if a.x == b.x {
        paint.line_segment([a,b],stroke);
        return;
    }

    let curve = |points| {
        paint.add(egui::epaint::CubicBezierShape::from_points_stroke(points,false,Color32::TRANSPARENT,stroke));
    };
    let radius = (b.x - a.x).abs().min(8.);
    let dx = (b.x-a.x).signum() * radius;
    // A quarter-circle leaves the merge horizontally or enters the parent
    // horizontally. Only a lane shift uses the whole row for an S curve.
    let k = 0.552_285;
    if split {
        let turn = pos2(b.x - dx, a.y);
        let exit = pos2(b.x, a.y + radius);
        paint.line_segment([a, turn], stroke);
        curve([turn,turn+vec2(dx*k,0.),exit-vec2(0.,radius*k),exit]);
        paint.line_segment([exit,b],stroke);
    } else if join {
        let turn = pos2(a.x,b.y-radius);
        let exit = pos2(a.x+dx,b.y);
        paint.line_segment([a,turn],stroke);
        curve([turn, turn+vec2(0.,radius*k),exit-vec2(dx*k,0.),exit]);
        paint.line_segment([exit,b],stroke);
    } else {
        let tangent = vec2(0.,(b.y-a.y)*0.64);
        curve([a,a+tangent,b-tangent,b]);
    }
}

pub(super) fn draw(paint:&Painter, rows:&[Commit], index:usize, rect:Rect, head:bool, p:Palette) -> f32 {
    let row=&rows[index];
    let cy=rect.center().y;
    let scale=paint.pixels_per_point();
    let x=|lane:usize| {
        let offset=rect.left()+11.+lane.min(12) as f32*14.;
        ((offset*scale).floor()+0.5)/scale
    };
    for i in index.saturating_sub(1)..=index {
        let source=&rows[i];
        let y=if i==index {cy} else {cy-rect.height()};
        for &(from,to,k) in &source.edges {
            let split = from == source.lane && source.parents.len()>1 && from!=to;
            let join = rows.get(i+1).is_some_and(|next| to==next.lane);
            edge(paint,pos2(x(from),y),pos2(x(to),y+rect.height()),split,join,color(k));
        }
    }
    let center=pos2(x(row.lane),cy);
    let ink=color(row.color);
    if row.parents.len()>1 || head {
        paint.circle(center,5.35,p.bg,Stroke::new(1.45_f32,ink));
        if row.parents.len()>1 {
            paint.add(Shape::line(vec![center+vec2(-2.45,-0.9),center+vec2(0.,1.45),center+vec2(2.45,-0.9)],Stroke::new(1.4_f32,ink)));
        } else {
            paint.circle_filled(center,2.5,ink);
        }
    } else {
        paint.circle_filled(center,if row.is_stash(){2.9}else{2.35},ink);
    }
    // Reserve the incoming bend too; a converging lane can otherwise run
    // underneath the subject or the first ref badge on the parent row.
    let mut right = row.lane.max(row.lanes.saturating_sub(1));
    if let Some(previous) = index.checked_sub(1).and_then(|i|rows.get(i)) {
        for &(from,to,_) in &previous.edges {
            if to==row.lane && from>to {right=right.max(from);}
        }
    }
    x(right)+11.
}
