//! GPU feedback effects for the Windows Media Player–style visualizations.
//!
//! WMP's Ambience and Battery presets get their look from video feedback: every frame is the
//! previous one, slightly zoomed, rotated and color-shifted, with the new audio shape drawn on
//! top. FFmpeg graphs cannot loop back, so mpv only draws that audio-driven "seed" (a scope,
//! waveform or bars) into a texture here, and two shader passes do the rest:
//!
//! 1. feedback: `next = max(warp(previous) · decay, colorize(seed))` into a half-float ping-pong
//!    buffer (half floats so the trails fade out smoothly instead of sticking at low 8-bit values);
//! 2. present: the buffer, through a palette for Fire Storm / Ocean Mist, into the texture egui shows.
//!
//! Motion is scaled by the time since the previous step, so extra repaints (mouse moves) do not
//! speed the animation up.

use std::time::Instant;

use eframe::glow::{self, HasContext};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Swirl,
    Tunnel,
    Alchemy,
    FireStorm,
    OceanMist,
}

impl Effect {
    fn id(self) -> i32 {
        match self {
            Self::Swirl => 0,
            Self::Tunnel => 1,
            Self::Alchemy => 2,
            Self::FireStorm => 3,
            Self::OceanMist => 4,
        }
    }
}

/// Lazily created feedback renderer; `Failed` keeps a GL without the needed features from retrying.
#[derive(Default)]
pub enum Slot {
    #[default]
    Untried,
    Failed,
    Ready(Feedback),
}

impl Slot {
    /// The renderer, created on first use. `None` if this GL cannot run it.
    pub fn get(&mut self, gl: &glow::Context) -> Option<&mut Feedback> {
        if matches!(self, Slot::Untried) {
            *self = match unsafe { Feedback::new(gl) } {
                Ok(f) => Slot::Ready(f),
                Err(e) => {
                    eprintln!("visualization effects disabled: {e}");
                    Slot::Failed
                }
            };
        }
        match self {
            Slot::Ready(f) => Some(f),
            _ => None,
        }
    }
}

struct Target {
    texture: glow::Texture,
    fbo: glow::Framebuffer,
}

pub struct Feedback {
    feedback: glow::Program,
    present: glow::Program,
    vao: glow::VertexArray,
    seed: Option<Target>,
    buffers: Vec<Target>,
    current: usize,
    size: (i32, i32),
    started: Instant,
    last: Option<Instant>,
}

const VERTEX: &str = r#"
out vec2 v_uv;
void main() {
    // One triangle covering the viewport.
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// Texture space: v_uv.y = 0 is the top of the picture (mpv's rows), so "up" is −y.
const FEEDBACK: &str = r#"
uniform sampler2D u_prev;
uniform sampler2D u_seed;
uniform vec2 u_res;
uniform float u_time;
uniform float u_k;
uniform int u_mode;
in vec2 v_uv;
out vec4 o_color;

const float PI = 3.14159265;

float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
vec3 hue_shift(vec3 c, float a) {
    const vec3 k = vec3(0.57735);
    float ca = cos(a);
    return c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
}
vec3 rainbow(float t) { return 0.5 + 0.5 * cos(6.28318 * (t + vec3(0.0, 0.33, 0.67))); }
vec2 rot(vec2 p, float a) { float c = cos(a), s = sin(a); return vec2(c * p.x - s * p.y, s * p.x + c * p.y); }
float bright(vec3 c) { return max(c.r, max(c.g, c.b)); }

void main() {
    float aspect = u_res.x / u_res.y;
    vec2 p = v_uv - 0.5;
    p.x *= aspect;
    float r = length(p);
    float k = u_k;
    float seed = bright(texture(u_seed, v_uv).rgb);

    if (u_mode == 3) {
        // Fire Storm: heat rises with a flickering sideways wobble.
        float n = noise(vec2(v_uv.x * 14.0, v_uv.y * 8.0 + u_time * 2.5));
        vec2 uv = v_uv + vec2((n - 0.5) * 0.006 * k, 0.0075 * k);
        float heat = texture(u_prev, uv).r * pow(0.955 - 0.035 * n, k);
        o_color = vec4(vec3(max(heat - 0.002 * k, seed * 0.85)), 1.0);
        return;
    }
    if (u_mode == 4) {
        // Ocean Mist: the wave drifts up and sways like mist over water.
        float n = noise(vec2(v_uv.x * 6.0 + u_time * 0.4, v_uv.y * 5.0));
        vec2 uv = v_uv + vec2(0.004 * k * sin(v_uv.y * 12.0 + u_time) + (n - 0.5) * 0.004 * k, 0.003 * k);
        float mist = texture(u_prev, uv).r * pow(0.955, k);
        o_color = vec4(vec3(max(mist - 0.002 * k, seed * 0.8)), 1.0);
        return;
    }

    vec2 q;
    float decay;
    float hue;
    vec3 color;
    if (u_mode == 0) {
        // Swirl: a vortex, strongest in the middle, slowly breathing.
        float swirl = (0.022 + 0.012 * sin(u_time * 0.21)) * (1.0 - min(r, 1.0));
        q = rot(p, -swirl * k) * pow(0.992, k);
        q += 0.004 * k * vec2(sin(p.y * 9.0 + u_time * 0.7), cos(p.x * 9.0 + u_time * 0.9));
        decay = 0.965;
        hue = 0.025;
        color = rainbow(u_time * 0.05 + r * 0.8) * seed;
    } else if (u_mode == 1) {
        // Tunnel: the waveform seen through a turning 12-way kaleidoscope, flowing outwards.
        float a = atan(p.y, p.x) + u_time * 0.15;
        float seg = PI / 3.0;
        a = abs(mod(a, seg) - seg * 0.5);
        vec2 kp = vec2(cos(a), sin(a)) * r * 1.6;
        // Born in the middle only, so the shapes fly out along the tunnel.
        seed = bright(texture(u_seed, vec2(kp.x / aspect, kp.y) + 0.5).rgb) * smoothstep(0.42, 0.12, r);
        q = rot(p, 0.012 * k) * pow(0.975, k);
        decay = 0.93;
        hue = 0.035;
        color = rainbow(u_time * 0.08 + r * 1.5) * seed;
    } else {
        // Alchemy: dots smeared by a pulsing zoom that drifts around.
        float z = 0.985 + 0.01 * sin(u_time * 0.5);
        q = rot(p, 0.03 * sin(u_time * 0.23) * k) * pow(z, k);
        q += 0.006 * k * (vec2(noise(p * 4.0 + u_time * 0.3), noise(p * 4.0 - u_time * 0.3)) - 0.5);
        decay = 0.95;
        hue = 0.02;
        color = rainbow(u_time * 0.03 + atan(p.y, p.x) / 6.28318) * seed;
    }
    vec2 uv = vec2(q.x / aspect, q.y) + 0.5;
    vec3 prev = vec3(0.0);
    if (uv.x >= 0.0 && uv.y >= 0.0 && uv.x <= 1.0 && uv.y <= 1.0) {
        prev = texture(u_prev, uv).rgb;
    }
    prev = max(hue_shift(prev, hue * k) * pow(decay, k) - 0.002 * k, 0.0);
    o_color = vec4(max(prev, color), 1.0);
}
"#;

const PRESENT: &str = r#"
uniform sampler2D u_src;
uniform int u_mode;
in vec2 v_uv;
out vec4 o_color;

vec3 fire(float t) {
    t = pow(clamp(t, 0.0, 1.0), 0.8) * 3.0;
    return clamp(vec3(t, t - 1.0, t - 2.0), 0.0, 1.0);
}
vec3 ocean(float t) {
    t = clamp(t, 0.0, 1.0);
    return clamp(vec3(t * t * 1.3 - 0.25, t * 1.05, 0.2 + t), 0.0, 1.0) * smoothstep(0.0, 0.1, t);
}

void main() {
    vec3 c = texture(u_src, v_uv).rgb;
    if (u_mode == 3) c = fire(c.r * 1.1);
    else if (u_mode == 4) c = ocean(c.r);
    o_color = vec4(c, 1.0);
}
"#;

unsafe fn compile(gl: &glow::Context, prelude: &str, vertex: &str, fragment: &str) -> Result<glow::Program, String> {
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, source) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{prelude}{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        Ok(program)
    }
}

/// A texture of `w`×`h` with a framebuffer around it; `None` if the format cannot be rendered to.
unsafe fn target(gl: &glow::Context, w: i32, h: i32, half_float: bool) -> Option<Target> {
    unsafe {
        let texture = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (param, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
        }
        let (internal, kind) = if half_float { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
        gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, w, h, 0, glow::RGBA, kind, glow::PixelUnpackData::Slice(None));
        gl.bind_texture(glow::TEXTURE_2D, None);
        let fbo = gl.create_framebuffer().ok()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
        let complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        if complete {
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            Some(Target { texture, fbo })
        } else {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(texture);
            None
        }
    }
}

impl Feedback {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err(format!("{version:?} has no gl_VertexID / in-out interface"));
        }
        let mut prelude = format!("{}\n", version.version_declaration());
        if version.is_embedded() {
            prelude.push_str("precision highp float;\n");
        }
        unsafe {
            Ok(Self {
                feedback: compile(gl, &prelude, VERTEX, FEEDBACK)?,
                present: compile(gl, &prelude, VERTEX, PRESENT)?,
                vao: gl.create_vertex_array()?,
                seed: None,
                buffers: Vec::new(),
                current: 0,
                size: (0, 0),
                started: Instant::now(),
                last: None,
            })
        }
    }

    unsafe fn release(&mut self, gl: &glow::Context) {
        for t in self.seed.take().into_iter().chain(self.buffers.drain(..)) {
            unsafe {
                gl.delete_framebuffer(t.fbo);
                gl.delete_texture(t.texture);
            }
        }
    }

    /// The framebuffer mpv should render this frame's seed into (`w`×`h`, recreated on resize).
    /// Leaves that framebuffer bound.
    pub unsafe fn seed_framebuffer(&mut self, gl: &glow::Context, w: i32, h: i32) -> Option<glow::Framebuffer> {
        unsafe {
            if self.size != (w, h) || self.seed.is_none() {
                self.release(gl);
                self.seed = target(gl, w, h, false);
                for _ in 0..2 {
                    if let Some(t) = target(gl, w, h, true).or_else(|| target(gl, w, h, false)) {
                        self.buffers.push(t);
                    }
                }
                self.size = (w, h);
                self.last = None;
            }
            if self.buffers.len() < 2 {
                return None;
            }
            let fbo = self.seed.as_ref()?.fbo;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            Some(fbo)
        }
    }

    /// Draws the current picture into `output` without advancing (paused playback).
    pub unsafe fn hold(&mut self, gl: &glow::Context, effect: Effect, output: glow::Framebuffer) {
        // Resume from here, not with a catch-up jump.
        self.last = None;
        if self.buffers.len() == 2 {
            unsafe { self.present(gl, effect, output, self.current) };
        }
    }

    /// The `buffer` through the effect's palette into `output`.
    unsafe fn present(&self, gl: &glow::Context, effect: Effect, output: glow::Framebuffer, buffer: usize) {
        let (w, h) = self.size;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.viewport(0, 0, w, h);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(output));
            gl.use_program(Some(self.present));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.buffers[buffer].texture));
            let p = self.present;
            gl.uniform_1_i32(gl.get_uniform_location(p, "u_src").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(p, "u_mode").as_ref(), effect.id());
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// Advances the effect with the seed mpv just rendered and draws the result into `output`.
    pub unsafe fn run(&mut self, gl: &glow::Context, effect: Effect, output: glow::Framebuffer) {
        let (Some(seed), true) = (self.seed.as_ref(), self.buffers.len() == 2) else { return };
        let now = Instant::now();
        // 1.0 per frame at 30 fps; capped so a stall does not jump far ahead.
        let k = self.last.map_or(1.0, |t| (now - t).as_secs_f32() * 30.0).min(4.0);
        self.last = Some(now);
        let time = (now - self.started).as_secs_f32();
        let (w, h) = self.size;
        let (prev, next) = (&self.buffers[self.current], &self.buffers[1 - self.current]);
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.viewport(0, 0, w, h);
            gl.bind_vertex_array(Some(self.vao));

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(next.fbo));
            gl.use_program(Some(self.feedback));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(prev.texture));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(seed.texture));
            let p = self.feedback;
            gl.uniform_1_i32(gl.get_uniform_location(p, "u_prev").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(p, "u_seed").as_ref(), 1);
            gl.uniform_2_f32(gl.get_uniform_location(p, "u_res").as_ref(), w as f32, h as f32);
            gl.uniform_1_f32(gl.get_uniform_location(p, "u_time").as_ref(), time);
            gl.uniform_1_f32(gl.get_uniform_location(p, "u_k").as_ref(), k);
            gl.uniform_1_i32(gl.get_uniform_location(p, "u_mode").as_ref(), effect.id());
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.current = 1 - self.current;
        unsafe { self.present(gl, effect, output, self.current) };
    }
}
