//! Draws straight strokes, of which the arrows of the graph are made. All of them go to the graphics
//! card in one piece, so there may be many thousands.

use std::sync::{Arc, OnceLock};

use iced::advanced::graphics::color;
use iced::widget::shader::{self, Viewport};
use iced::{Color, Point, Rectangle, mouse, wgpu};

use crate::viewer::Message;

/// A stroke with round ends, in logical pixels from the corner of what draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub from: Point,
    pub to: Point,
    /// At both ends.
    pub widths: (f32, f32),
    pub colour: Color,
}

/// The numbers for a stroke on the graphics card, and how many bytes they are.
const WORDS: usize = 10;
const BYTES: usize = 4 * WORDS;

impl Stroke {
    /// `grown` is how large the graph is while it grows, of its real size.
    fn words(&self, corner: Point, scale: f32, grown: f32) -> [f32; WORDS] {
        let [red, green, blue, alpha] = color::pack(self.colour).components();
        [
            (corner.x + self.from.x * grown) * scale,
            (corner.y + self.from.y * grown) * scale,
            (corner.x + self.to.x * grown) * scale,
            (corner.y + self.to.y * grown) * scale,
            red * alpha,
            green * alpha,
            blue * alpha,
            alpha,
            self.widths.0 * scale * grown,
            self.widths.1 * scale * grown,
        ]
    }
}

/// Strokes as a part of the window.
#[derive(Clone, Debug)]
pub struct Strokes(pub Arc<Vec<Stroke>>);

impl shader::Program<Message> for Strokes {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, (): &(), _: mouse::Cursor, bounds: Rectangle) -> Primitive {
        Primitive {
            strokes: Arc::clone(&self.0),
            width: bounds.width,
            prepared: OnceLock::new(),
        }
    }
}

#[derive(Debug)]
pub struct Primitive {
    strokes: Arc<Vec<Stroke>>,
    /// Of the graph, whatever is done to it on its way to the screen.
    width: f32,
    /// The first one among all strokes of this frame, and the size of the screen.
    prepared: OnceLock<(u32, [f32; 2])>,
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let screen = [viewport.physical_width(), viewport.physical_height()];
        let screen = screen.map(|side| side as f32);
        let mut start = pipeline.bytes.len();
        let _ = self.prepared.set(((start / BYTES) as u32, screen));
        let (corner, scale) = (bounds.position(), viewport.scale_factor());
        let grown = bounds.width / self.width.max(1.0);
        for stroke in &*self.strokes {
            let words = stroke.words(corner, scale, grown);
            let bytes = words.iter().flat_map(|word| word.to_ne_bytes());
            pipeline.bytes.extend(bytes);
        }
        if pipeline.bytes.len() as u64 > pipeline.strokes.size() {
            let size = pipeline.bytes.len().next_power_of_two() as u64;
            pipeline.strokes = stroke_buffer(device, size);
            start = 0;
        }
        queue.write_buffer(&pipeline.strokes, start as u64, &pipeline.bytes[start..]);
        let words = [screen[0], screen[1], 0.0, 0.0];
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_ne_bytes()).collect();
        queue.write_buffer(&pipeline.screen, 0, &bytes);
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some((first, [width, height])) = self.prepared.get() else {
            return true;
        };
        // As for the pages: OpenGL would move what begins between two pixels.
        pass.set_viewport(0.0, 0.0, *width, *height, 0.0, 1.0);
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bindings, &[]);
        pass.set_vertex_buffer(0, pipeline.strokes.slice(..));
        pass.draw(0..4, *first..*first + self.strokes.len() as u32);
        true
    }
}

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    strokes: wgpu::Buffer,
    /// All strokes of this frame.
    bytes: Vec<u8>,
}

fn stroke_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("strokes"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("strokes.wgsl"));
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x2];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("strokes"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: BYTES as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    ..format.into()
                })],
            }),
            multiview: None,
            cache: None,
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            screen,
            bindings,
            strokes: stroke_buffer(device, 1 << 16),
            bytes: Vec::new(),
        }
    }

    /// Called after each frame.
    fn trim(&mut self) {
        self.bytes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_goes_to_the_card_in_physical_pixels() {
        let stroke = Stroke {
            from: Point::new(1.0, 2.0),
            to: Point::new(3.0, 5.0),
            widths: (4.0, 0.0),
            colour: Color::from_rgba(1.0, 0.5, 0.0, 0.5),
        };
        let words = stroke.words(Point::new(10.0, 20.0), 2.0, 1.0);
        assert_eq!(words[..4], [22.0, 44.0, 26.0, 50.0]);
        assert_eq!(words[4..], [0.5, 0.25, 0.0, 0.5, 8.0, 0.0]);
    }
}
