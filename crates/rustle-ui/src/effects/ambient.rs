//! Animated ambient backdrop behind the whole application ("Living Themes").
//!
//! Each theme owns an atmosphere (pattern + three glow colors). The shader
//! draws it at window resolution in linear RGB; the UI paints translucent glass
//! chrome above it so the motion shows through. Switching themes crossfades
//! the previous atmosphere into the current one without rebuilding the UI.

use bytemuck::{Pod, Zeroable};
use iced::widget::shader::{self, Viewport};
use iced::{Rectangle, mouse, wgpu};

use crate::theme::palette::{ThemeId, linear_rgb, palette};

/// Duration of the atmosphere crossfade when the theme changes.
pub const MORPH_SECONDS: f32 = 0.65;

/// Uniform block shared with `AMBIENT_SHADER`. Layout is 144 bytes.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct AmbientUniforms {
    pub resolution: [f32; 2],
    pub time: f32,
    pub energy: f32,
    /// Current theme canvas (linear RGB).
    pub base: [f32; 4],
    /// Incoming atmosphere colors (linear RGB).
    pub color_a: [f32; 4],
    pub color_b: [f32; 4],
    pub color_c: [f32; 4],
    /// Outgoing atmosphere colors while morphing (linear RGB).
    pub prev_a: [f32; 4],
    pub prev_b: [f32; 4],
    pub prev_c: [f32; 4],
    pub pattern: f32,
    pub prev_pattern: f32,
    pub blend: f32,
    pub dark: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct AmbientTarget {
    base: [f32; 3],
    colors: [[f32; 4]; 3],
    pattern: f32,
    dark: bool,
}

impl AmbientTarget {
    fn from_theme(theme: ThemeId) -> Self {
        let atmosphere = theme.atmosphere();
        let colors = atmosphere.linear();
        Self {
            base: linear_rgb(palette(theme).canvas),
            colors: [
                into_rgba(colors[0]),
                into_rgba(colors[1]),
                into_rgba(colors[2]),
            ],
            pattern: atmosphere.pattern.id(),
            dark: atmosphere.dark,
        }
    }
}

fn into_rgba(rgb: [f32; 3]) -> [f32; 4] {
    [rgb[0], rgb[1], rgb[2], 1.0]
}

/// WGSL source for the ambient backdrop. Requires `super::color_shader`.
pub(super) const AMBIENT_SHADER: &str = r#"
struct Uniforms {
    resolution: vec2f,
    time: f32,
    energy: f32,
    base: vec4f,
    color_a: vec4f,
    color_b: vec4f,
    color_c: vec4f,
    prev_a: vec4f,
    prev_b: vec4f,
    prev_c: vec4f,
    pattern: f32,
    prev_pattern: f32,
    blend: f32,
    dark: f32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOut {
    let uv = vec2f(
        f32((vertex_index << 1u) & 2u),
        f32(vertex_index & 2u)
    );
    return VertexOut(vec4f(uv * 2.0 - 1.0, 0.0, 1.0), uv);
}

const INV_255: f32 = 1.0 / 255.0;
const HALF_INV_255: f32 = 0.5 / 255.0;
const GRADIENT_NOISE_A: f32 = 52.9829189;
const GRADIENT_NOISE_B: vec2f = vec2f(0.06711056, 0.00583715);

fn gradient_noise(uv: vec2f) -> f32 {
    return fract(GRADIENT_NOISE_A * fract(dot(uv, GRADIENT_NOISE_B)));
}

fn hash22(p: vec2f) -> vec2f {
    return fract(sin(vec2f(
        p.x * 127.1 + p.y * 311.7,
        p.x * 269.5 + p.y * 183.3
    )) * 43758.5453);
}

fn hash21(x: f32, y: f32) -> f32 {
    return fract(sin(x * 127.1 + y * 311.7) * 43758.5453);
}

// Pattern 0: undulating aurora curtains with drifting color pools.
fn aurora(x: f32, y: f32, aspect: f32, t: f32, e: f32, c1: vec3f, c2: vec3f, c3: vec3f) -> vec4f {
    let flow = t * (0.085 + 0.09 * e);
    let y1 = 0.24 + 0.13 * sin(x * 0.95 + flow * 1.25 + 0.4) + 0.045 * sin(x * 2.3 - flow * 1.8);
    let y2 = 0.50 + 0.12 * sin(x * 0.75 - flow * 1.0 + 1.9) + 0.040 * sin(x * 2.9 + flow * 0.9);
    let y3 = 0.76 + 0.12 * sin(x * 1.15 + flow * 0.8 + 3.4) + 0.045 * sin(x * 2.1 - flow * 1.2);
    let d1 = y - y1;
    let d2 = y - y2;
    let d3 = y - y3;
    let r1 = exp(-d1 * d1 * 55.0) + 0.30 * exp(-d1 * d1 * 9.0);
    let r2 = exp(-d2 * d2 * 48.0) + 0.26 * exp(-d2 * d2 * 8.0);
    let r3 = exp(-d3 * d3 * 52.0) + 0.24 * exp(-d3 * d3 * 8.5);

    let q1x = aspect * (0.24 + 0.20 * sin(flow * 0.63 + 0.4));
    let q1y = 0.30 + 0.24 * cos(flow * 0.47 + 1.1);
    let q2x = aspect * (0.78 + 0.16 * cos(flow * 0.52 + 2.0));
    let q2y = 0.66 + 0.20 * sin(flow * 0.59 + 0.3);
    let p1 = vec2f(x - q1x, y - q1y);
    let p2 = vec2f(x - q2x, y - q2y);
    let h1 = exp(-dot(p1, p1) * 2.4);
    let h2 = exp(-dot(p2, p2) * 2.1);

    let boost = 0.66 + 0.58 * e;
    let w1 = r1 * (0.62 + 0.50 * h2) * boost;
    let w2 = r2 * (0.58 + 0.45 * h1) * boost;
    let w3 = r3 * (0.66 + 0.40 * h1) * boost;
    let pool = (0.20 * h1 + 0.16 * h2) * boost;
    let rgb = c1 * w1 + c2 * w2 + c3 * w3 + c3 * (pool * 0.6) + c2 * (pool * 0.4);
    return vec4f(rgb, clamp(w1 + w2 + w3 + pool, 0.0, 1.0));
}

// Pattern 1: rising ember particles in a warm haze.
fn ember_layer(
    x: f32, y: f32, aspect: f32, t: f32, e: f32,
    cols_ratio: f32, cells_y: f32, rad_base: f32, bright: f32, seed: f32,
    c1: vec3f, c2: vec3f, boost: f32
) -> vec4f {
    let cells_x = aspect * cols_ratio;
    let gx = x * cells_x;
    let gy = y * cells_y;
    let cell = floor(vec2f(gx, gy));
    let f = vec2f(gx - cell.x, gy - cell.y);
    var rgb = vec3f(0.0);
    var mask = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let id_x = cell.x + f32(i);
            let id_y = cell.y + f32(j);
            let rnd = hash22(vec2f(id_x + seed, id_y - seed * 0.7));
            let r1 = rnd.x;
            let r2 = rnd.y;
            let speed = 0.55 + 0.7 * r1;
            let phase = fract(r2 + t * speed * (0.055 + 0.045 * e));
            let sway = 0.5 + 0.34 * sin(t * (0.22 + 0.25 * r1) + r2 * 6.283 + id_y * 1.7);
            let lx = f32(i) + sway;
            let ly = f32(j) + (1.08 - 1.12 * phase);
            let dx = (f.x - lx) / cells_x;
            let dy = (f.y - ly) / cells_y;
            let d2 = dx * dx + dy * dy;
            let rad = rad_base * (0.6 + 0.8 * r1);
            let w = exp(-d2 / (rad * rad));
            let fade = smoothstep(0.0, 0.22, phase) * (1.0 - smoothstep(0.72, 1.0, phase));
            let twinkle = 0.68 + 0.32 * sin(t * (1.3 + 1.8 * r1) + r2 * 23.0);
            let val = w * fade * twinkle * bright * boost;
            let tint = mix(c2, c1, r1);
            rgb += tint * (val * 0.9);
            mask = clamp(mask + val * 0.8, 0.0, 1.0);
        }
    }
    return vec4f(rgb, mask);
}

fn ember(x: f32, y: f32, aspect: f32, t: f32, e: f32, c1: vec3f, c2: vec3f, c3: vec3f) -> vec4f {
    let low = 1.0 - y;
    let haze = exp(-low * low * 3.2) * 0.30 + 0.10;
    let orb = vec2f(x - aspect * 0.72, y - 0.86);
    let haze2 = exp(-dot(orb, orb) * 3.0) * 0.30;
    let boost = 0.68 + 0.55 * e;
    let rgb = c2 * (haze * 0.34 * boost) + c1 * (haze2 * boost)
        + c3 * 0.0;
    let mask = clamp(haze * 0.6 + haze2 * 0.7, 0.0, 1.0);
    let l1 = ember_layer(x, y, aspect, t, e, 3.6, 2.6, 0.030, 0.75, 11.3, c1, c2, boost);
    let l2 = ember_layer(x, y, aspect, t, e, 6.4, 4.2, 0.016, 0.55, 47.7, c1, c2, boost);
    return vec4f(
        rgb + l1.rgb + l2.rgb,
        clamp(mask + l1.a + l2.a, 0.0, 1.0)
    );
}

// Pattern 2: striped synth sun, horizon glow and perspective grid.
fn neon(x: f32, y: f32, aspect: f32, t: f32, e: f32, c1: vec3f, c2: vec3f, c3: vec3f) -> vec4f {
    let horizon = 0.60;
    let boost = 0.70 + 0.52 * e;
    var rgb = vec3f(0.0);
    var mask = 0.0;

    // Stars above the horizon.
    let sp = vec2f(x, y) * 46.0;
    let cell = floor(sp);
    let sf = sp - cell;
    let sr = hash22(vec2f(cell.x + 3.1, cell.y + 7.7));
    let present = step(0.80, hash21(cell.x + 13.0, cell.y + 5.0));
    let star_d = sf - vec2f(0.2 + 0.6 * sr.x, 0.2 + 0.6 * sr.y);
    let star = exp(-dot(star_d, star_d) * 160.0);
    let tw = 0.45 + 0.55 * sin(t * (1.2 + 2.0 * sr.x) + sr.y * 40.0);
    let star_mask = star * present * tw * (1.0 - smoothstep(horizon - 0.15, horizon, y));
    rgb += c3 * (star_mask * 0.8 * boost);
    mask = clamp(mask + star_mask * 0.5, 0.0, 1.0);

    // Striped sun disc with halo.
    let sun_pos = vec2f(aspect * 0.70, 0.36);
    let sun_r = 0.205;
    let sd = length(vec2f(x, y) - sun_pos);
    let disc = 1.0 - smoothstep(sun_r - 0.008, sun_r, sd);
    let below = smoothstep(sun_pos.y - 0.01, sun_pos.y + 0.02, y);
    let slit = smoothstep(0.02, 0.05, abs(fract((y - sun_pos.y) * 27.0 + 0.5) - 0.5));
    let sun = disc * mix(1.0, slit, below);
    let sun_col = mix(c2, c1, clamp(sd / sun_r, 0.0, 1.0));
    let halo = exp(-sd * sd * 5.5);
    rgb += sun_col * ((sun + halo * 0.42) * boost);
    mask = clamp(mask + clamp(sun * 0.95 + halo * 0.35, 0.0, 1.0), 0.0, 1.0);

    // Horizon line and glow.
    let dy_h = y - horizon;
    let line_h = exp(-dy_h * dy_h * 1600.0);
    let glow_h = exp(-dy_h * dy_h * 26.0);
    rgb += c1 * (line_h * 0.75 * boost) + c2 * (glow_h * 0.22 * boost);
    mask = clamp(mask + line_h * 0.5 + glow_h * 0.2, 0.0, 1.0);

    // Perspective floor grid below the horizon.
    let dy = max(y - horizon, 1e-4);
    let floor_mask = step(horizon, y);
    let vx = (x - aspect * 0.5) / dy;
    let fx = abs(fract(vx * 0.30) - 0.5);
    let line_x = 1.0 - smoothstep(0.44, 0.5, fx);
    let z = 1.0 / (dy + 0.045);
    let fz = abs(fract(z * 0.55 - t * (0.14 + 0.12 * e)) - 0.5);
    let line_y = 1.0 - smoothstep(0.40, 0.5, fz);
    let grid = max(line_x * 0.8, line_y * 0.95);
    let fade = smoothstep(0.0, 0.035, dy) * exp(-dy * 2.3);
    let floor_v = grid * fade * floor_mask;
    rgb += c3 * (floor_v * 0.85 * boost) + c2 * (floor_v * floor_v * 0.35 * boost);
    mask = clamp(mask + floor_v * 0.7, 0.0, 1.0);

    return vec4f(rgb, mask);
}

fn sample_pattern(
    pattern: f32, x: f32, y: f32, aspect: f32, t: f32, e: f32,
    c1: vec3f, c2: vec3f, c3: vec3f
) -> vec4f {
    if (pattern < 0.5) {
        return aurora(x, y, aspect, t, e, c1, c2, c3);
    }
    if (pattern < 1.5) {
        return ember(x, y, aspect, t, e, c1, c2, c3);
    }
    return neon(x, y, aspect, t, e, c1, c2, c3);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4f {
    // Flip Y so uv.y = 0 is the top of the window (matches the card previews).
    let uv = vec2f(in.uv.x, 1.0 - in.uv.y);
    let aspect = max(u.resolution.x, 1.0) / max(u.resolution.y, 1.0);
    let x = uv.x * aspect;
    let y = uv.y;

    var col = sample_pattern(
        u.pattern, x, y, aspect, u.time, u.energy,
        u.color_a.rgb, u.color_b.rgb, u.color_c.rgb
    );
    if (u.blend < 0.999) {
        let prev = sample_pattern(
            u.prev_pattern, x, y, aspect, u.time, u.energy,
            u.prev_a.rgb, u.prev_b.rgb, u.prev_c.rgb
        );
        col = mix(prev, col, smoothstep(0.0, 1.0, clamp(u.blend, 0.0, 1.0)));
    }

    let base = u.base.rgb;
    var out_rgb = base + col.rgb * 0.30;
    if (u.dark < 0.5) {
        out_rgb = mix(base, col.rgb, clamp(col.a, 0.0, 1.0) * 0.8);
    }
    let vig = 1.0 - 0.22 * smoothstep(0.45, 1.0, length(vec2f(uv.x - 0.5, (uv.y - 0.5) * 1.1)));
    out_rgb = clamp(out_rgb * vig, vec3f(0.0), vec3f(1.0));

    let dither = INV_255 * gradient_noise(in.position.xy) - HALF_INV_255;
    return color_output(out_rgb, 1.0, dither);
}
"#;

pub struct AmbientPipeline {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl shader::Pipeline for AmbientPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Ambient Backdrop Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(super::color_shader(
                AMBIENT_SHADER,
                format,
            ))),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Ambient Backdrop Uniforms"),
            size: std::mem::size_of::<AmbientUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Ambient Backdrop Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Ambient Backdrop Bind Group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Ambient Backdrop Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Ambient Backdrop Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniform_buffer,
            bind_group,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AmbientPrimitive {
    uniforms: AmbientUniforms,
}

impl shader::Primitive for AmbientPrimitive {
    type Pipeline = AmbientPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let mut uniforms = self.uniforms;
        uniforms.resolution = [bounds.width.max(1.0), bounds.height.max(1.0)];
        queue.write_buffer(&pipeline.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, &pipeline.bind_group, &[]);
        render_pass.draw(0..3, 0..1);
        true
    }
}

/// Shared live state for every ambient backdrop surface (main window and the
/// Theme Studio stage). Render it with `iced::widget::shader(program)`.
#[derive(Debug, Clone)]
pub struct AmbientBackdropProgram {
    current: AmbientTarget,
    previous: AmbientTarget,
    blend: f32,
    time: f32,
    energy: f32,
}

impl AmbientBackdropProgram {
    pub fn new(theme: ThemeId) -> Self {
        let target = AmbientTarget::from_theme(theme);
        Self {
            current: target,
            previous: target,
            blend: 1.0,
            time: 0.0,
            energy: 0.0,
        }
    }

    /// Morph toward a new theme's atmosphere. The previous atmosphere fades
    /// out over `MORPH_SECONDS`.
    pub fn set_theme(&mut self, theme: ThemeId) {
        let next = AmbientTarget::from_theme(theme);
        if next == self.current {
            return;
        }
        self.previous = self.current;
        self.current = next;
        self.blend = 0.0;
    }

    /// Advance animation by `dt` seconds of real time with the current audio
    /// RMS level (0..1). Energy attacks quickly and releases slowly.
    pub fn tick(&mut self, dt: f32, rms: f32) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }
        self.time = (self.time + dt) % 3600.0;
        self.blend = (self.blend + dt / MORPH_SECONDS).min(1.0);
        let target = (rms * 2.4).clamp(0.0, 1.0);
        let rate = if target > self.energy { 14.0 } else { 3.0 };
        self.energy += (target - self.energy) * (1.0 - (-rate * dt).exp());
    }

    pub fn uniforms(&self) -> AmbientUniforms {
        AmbientUniforms {
            resolution: [1.0, 1.0],
            time: self.time,
            energy: self.energy,
            base: into_rgba(self.current.base),
            color_a: self.current.colors[0],
            color_b: self.current.colors[1],
            color_c: self.current.colors[2],
            prev_a: self.previous.colors[0],
            prev_b: self.previous.colors[1],
            prev_c: self.previous.colors[2],
            pattern: self.current.pattern,
            prev_pattern: self.previous.pattern,
            blend: self.blend,
            dark: f32::from(u8::from(self.current.dark)),
        }
    }
}

#[derive(Debug, Default)]
pub struct AmbientState;

impl<Message> shader::Program<Message> for AmbientBackdropProgram {
    type State = AmbientState;
    type Primitive = AmbientPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        AmbientPrimitive {
            uniforms: self.uniforms(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::ThemeId;

    #[test]
    fn uniform_block_matches_shader_layout() {
        assert_eq!(std::mem::size_of::<AmbientUniforms>(), 144);
        let uniforms = AmbientBackdropProgram::new(ThemeId::Midnight).uniforms();
        assert_eq!(uniforms.blend, 1.0);
        assert_eq!(uniforms.dark, 1.0);
        assert_eq!(uniforms.pattern, 0.0);
        let bytes = bytemuck::bytes_of(&uniforms);
        // time at 8, energy at 12, base at 16, first color at 32, scalars at 128.
        assert_eq!(f32::from_ne_bytes(bytes[8..12].try_into().unwrap()), 0.0);
        assert_eq!(
            f32::from_ne_bytes(bytes[128..132].try_into().unwrap()),
            uniforms.pattern
        );
        assert_eq!(f32::from_ne_bytes(bytes[140..144].try_into().unwrap()), 1.0);
    }

    #[test]
    fn set_theme_morphs_only_when_theme_changes() {
        let mut program = AmbientBackdropProgram::new(ThemeId::Midnight);
        program.tick(0.05, 0.2);
        program.set_theme(ThemeId::Midnight);
        assert_eq!(program.uniforms().blend, 1.0);

        program.set_theme(ThemeId::NeonBloom);
        let mid = program.uniforms();
        assert_eq!(mid.blend, 0.0);
        assert_eq!(mid.pattern, 2.0);
        assert_eq!(mid.prev_pattern, 0.0);
        assert_eq!(mid.dark, 1.0);

        for _ in 0..6 {
            program.tick(0.05, 0.0);
        }
        let half = program.uniforms();
        assert!((half.blend - 0.3 / MORPH_SECONDS).abs() < 1e-3);
        // Single frames clamp dt to 0.1s, so the tail takes several frames.
        for _ in 0..10 {
            program.tick(MORPH_SECONDS, 0.0);
        }
        assert_eq!(program.uniforms().blend, 1.0);

        program.set_theme(ThemeId::Sakura);
        assert_eq!(program.uniforms().dark, 0.0);
        assert_eq!(program.uniforms().pattern, 1.0);
    }

    #[test]
    fn tick_smooths_energy_and_clamps_large_steps() {
        let mut program = AmbientBackdropProgram::new(ThemeId::Ember);
        program.tick(10.0, 1.0);
        let after = program.uniforms();
        // dt is clamped so a paused window does not jump the clock.
        assert!(after.time <= 0.1 + 1e-6);
        assert!(after.energy > 0.0 && after.energy < 1.0);
        for _ in 0..200 {
            program.tick(0.033, 1.0);
        }
        assert!(program.uniforms().energy > 0.9);
        for _ in 0..400 {
            program.tick(0.033, 0.0);
        }
        assert!(program.uniforms().energy < 0.01);
    }

    #[test]
    fn shader_compiles_for_both_attachment_encodings() {
        use iced::wgpu::{TextureFormat, naga};
        for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
            let assembled = super::super::color_shader(AMBIENT_SHADER, format);
            let module = naga::front::wgsl::parse_str(&assembled).expect("valid ambient shader");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("valid ambient shader bindings");
        }
    }
}
