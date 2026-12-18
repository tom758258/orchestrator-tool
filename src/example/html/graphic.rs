use std::io::Write;

use super::{Renderer, align, css_color, escape};
use crate::example::{Result, model::*};

fn paint(p: &Paint) -> String {
    let color = p.fill.as_deref().map(css_color).unwrap_or("none");
    let outline = p.stroke.as_ref().map(stroke).unwrap_or_default();
    format!("fill=\"{color}\" {outline}")
}

fn stroke(p: &Stroke) -> String {
    format!(
        "stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
        css_color(&p.color),
        p.width
    )
}

impl<W: Write> Renderer<'_, W> {
    pub(super) fn canvas(&mut self, p: &GraphicCanvas) -> Result<()> {
        let label = self.text("Graphic canvas", "圖形畫布");
        let (width, height) = (p.width, p.height);
        let max_width = (4096.0 * width / height).max(1.0);
        // The outer viewport can be letterboxed when its height is clamped.
        // Clip the scene to its logical bounds inside that viewport.
        write!(
            self.out,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"graphic-canvas\" viewBox=\"0 0 {width} {height}\" style=\"aspect-ratio:{width}/{height};max-width:{max_width}px\" role=\"img\" aria-label=\"{label}\"><svg width=\"{width}\" height=\"{height}\" overflow=\"hidden\">"
        )?;
        if let Some(background) = &p.background {
            let fit = match background.fit {
                ImageFit::Contain => "xMidYMid meet",
                ImageFit::Cover => "xMidYMid slice",
                ImageFit::Stretch => "none",
            };
            self.svg_image(&background.asset, width, height, fit)?;
        }
        for object in &p.objects {
            self.graphic(object)?;
        }
        write!(self.out, "</svg></svg>")?;
        Ok(())
    }

    fn svg_image(&mut self, key: &str, width: f64, height: f64, fit: &str) -> Result<()> {
        write!(
            self.out,
            "<image width=\"{width}\" height=\"{height}\" preserveAspectRatio=\"{fit}\" href=\""
        )?;
        self.image_data(key)?;
        write!(self.out, "\"/>")?;
        Ok(())
    }

    fn graphic(&mut self, object: &GraphicObject) -> Result<()> {
        if !object.visible {
            return Ok(());
        }
        let [a, b, c, d, e, f] = object.transform;
        write!(
            self.out,
            "<g transform=\"matrix({a} {b} {c} {d} {e} {f})\" opacity=\"{}\">",
            object.opacity
        )?;
        match &object.shape {
            GraphicShape::Rectangle(p) => write!(
                self.out,
                "<rect width=\"{}\" height=\"{}\" rx=\"{}\" {}/>",
                p.width,
                p.height,
                p.radius,
                paint(&p.paint)
            )?,
            GraphicShape::Ellipse(p) => {
                let (rx, ry) = (p.width / 2.0, p.height / 2.0);
                write!(
                    self.out,
                    "<ellipse cx=\"{rx}\" cy=\"{ry}\" rx=\"{rx}\" ry=\"{ry}\" {}/>",
                    paint(&p.paint)
                )?;
            }
            GraphicShape::Line(p) => write!(
                self.out,
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {}/>",
                p.start.x,
                p.start.y,
                p.end.x,
                p.end.y,
                stroke(&p.stroke)
            )?,
            GraphicShape::Arrow(p) => {
                let Point { x, y } = p.end;
                let angle = (y - p.start.y).atan2(x - p.start.x);
                let spread = std::f64::consts::PI * 0.85;
                let tip =
                    |angle: f64| (x + p.head_size * angle.cos(), y + p.head_size * angle.sin());
                let (ax, ay) = tip(angle + spread);
                let (bx, by) = tip(angle - spread);
                write!(
                    self.out,
                    "<path d=\"M {} {} L {x} {y} M {ax} {ay} L {x} {y} L {bx} {by}\" fill=\"none\" {}/>",
                    p.start.x,
                    p.start.y,
                    stroke(&p.stroke)
                )?;
            }
            GraphicShape::Freehand(p) => {
                write!(
                    self.out,
                    "<polyline fill=\"none\" {} points=\"",
                    stroke(&p.stroke)
                )?;
                for Point { x, y } in &p.points {
                    write!(self.out, "{x},{y} ")?;
                }
                write!(self.out, "\"/>")?;
            }
            GraphicShape::Image(p) => self.svg_image(&p.asset, p.width, p.height, "none")?,
            GraphicShape::Group(p) => {
                for child in &p.children {
                    self.graphic(child)?;
                }
            }
            GraphicShape::Text(p) => {
                let weight = if p.bold { "bold" } else { "normal" };
                let style = if p.italic { "italic" } else { "normal" };
                // Browser text layout preserves wrapping, explicit breaks and
                // bidirectional text without shipping a font or script.
                let text = escape(&p.text);
                write!(self.out, "<title>{text}</title><foreignObject width=\"{}\" height=\"100%\" style=\"overflow:visible\">
<div xmlns=\"http://www.w3.org/1999/xhtml\" style=\"white-space:pre-wrap;overflow-wrap:anywhere;font: {style} {weight} {}px/1.16 Arial,sans-serif;color:{};text-align:{}\">{text}</div></foreignObject>",
                    p.width, p.font_size, css_color(&p.color), align(p.alignment))?;
            }
        }
        write!(self.out, "</g>")?;
        Ok(())
    }
}
