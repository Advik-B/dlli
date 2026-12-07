//! What dlli draws with: the renderers it tries, in order, and what it got.
//!
//! All windows share one egui renderer, so one vertex and one index buffer
//! (see egui-wgpu's `Renderer`). Each paint copies into them and draws. A
//! driver that loses the sync between the copy and the draw shows another
//! frame's (or window's) shapes: torn text, long triangles, blank panes.
//! Older Intel graphics do that on Vulkan and on wgpu's own OpenGL, which
//! wgpu would pick first. So DirectX 12 goes first, and OpenGL goes through
//! eframe's glow instead.

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu::{self, Backends, DeviceType};
use serde::{Deserialize, Serialize};

/// The `renderer` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Auto,
    Dx12,
    Vulkan,
    Gl,
    Cpu,
}

impl Renderer {
    pub const ALL: [Renderer; 5] = [
        Renderer::Auto,
        Renderer::Dx12,
        Renderer::Vulkan,
        Renderer::Gl,
        Renderer::Cpu,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Renderer::Auto => "Auto",
            Renderer::Dx12 => "DX12",
            Renderer::Vulkan => "Vulkan",
            Renderer::Gl => "OpenGL",
            Renderer::Cpu => "CPU",
        }
    }

    /// The label on the Settings dialog's segments, which are narrow.
    pub fn short(self) -> &'static str {
        match self {
            Renderer::Auto => "Auto",
            Renderer::Dx12 => "DX12",
            Renderer::Vulkan => "VK",
            Renderer::Gl => "GL",
            Renderer::Cpu => "CPU",
        }
    }

    /// The start this setting asks for first, if it names one.
    fn attempt(self) -> Option<Attempt> {
        match self {
            Renderer::Auto => None,
            Renderer::Dx12 => Some(Attempt::Dx12),
            Renderer::Vulkan => Some(Attempt::Vulkan),
            Renderer::Gl => Some(Attempt::Glow),
            Renderer::Cpu => Some(Attempt::Warp),
        }
    }
}

/// One way to start, tried in turn until one makes the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// wgpu on DirectX 12, on a graphics card.
    Dx12,
    /// wgpu on Vulkan, on a graphics card.
    Vulkan,
    /// eframe's glow, on the card's OpenGL driver.
    Glow,
    /// wgpu on DirectX 12's software adapter: slow, but it opens.
    Warp,
}

/// Best first: DX12 is the path Windows drivers are tested hardest on.
const AUTO: [Attempt; 4] = [Attempt::Dx12, Attempt::Vulkan, Attempt::Glow, Attempt::Warp];

/// The starts to try for this setting: the one it names, then the rest of
/// Auto's order, so a setting the machine can't do never stops dlli opening.
pub fn attempts(choice: Renderer) -> Vec<Attempt> {
    let first = choice.attempt();
    first
        .into_iter()
        .chain(AUTO.into_iter().filter(|&a| Some(a) != first))
        .collect()
}

impl Attempt {
    pub fn name(self) -> &'static str {
        match self {
            Attempt::Dx12 => "DirectX 12",
            Attempt::Vulkan => "Vulkan",
            Attempt::Glow => "OpenGL",
            Attempt::Warp => "DirectX 12 on the CPU (WARP)",
        }
    }

    pub fn renderer(self) -> eframe::Renderer {
        match self {
            Attempt::Glow => eframe::Renderer::Glow,
            _ => eframe::Renderer::Wgpu,
        }
    }

    /// Points wgpu at this start's one backend and kind of adapter. This
    /// takes over from `WGPU_BACKEND`: the `renderer` setting is the knob.
    pub fn configure(self, wgpu: &mut WgpuConfiguration) {
        let WgpuSetup::CreateNew(setup) = &mut wgpu.wgpu_setup else {
            return;
        };
        let (backends, cpu) = match self {
            Attempt::Dx12 => (Backends::DX12, false),
            Attempt::Vulkan => (Backends::VULKAN, false),
            Attempt::Warp => (Backends::DX12, true),
            Attempt::Glow => return,
        };
        setup.instance_descriptor.backends = backends;
        // A debug build asks Vulkan for its debug messages, and in a 32-bit
        // build wgpu-hal reads them through a pointer that trips Rust's
        // debug checks: dlli-x86.exe aborts as it starts. Validation stays on.
        if cfg!(target_pointer_width = "32") {
            setup
                .instance_descriptor
                .flags
                .remove(wgpu::InstanceFlags::DEBUG);
        }
        setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, surface| {
            adapters
                .iter()
                .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                .filter_map(|a| {
                    let rank = match a.get_info().device_type {
                        DeviceType::Cpu => return cpu.then_some((0, a)),
                        _ if cpu => return None,
                        DeviceType::DiscreteGpu => 0,
                        DeviceType::IntegratedGpu => 1,
                        DeviceType::VirtualGpu => 2,
                        DeviceType::Other => 3,
                    };
                    Some((rank, a))
                })
                // The first of the best, as wgpu's own pick does.
                .min_by_key(|&(rank, _)| rank)
                .map(|(_, a)| a.clone())
                .ok_or_else(|| {
                    if cpu {
                        "no software adapter".to_owned()
                    } else {
                        "no graphics card adapter".to_owned()
                    }
                })
        }));
    }
}

/// A start that failed before the app was made, and why.
#[derive(Clone, Debug)]
pub struct Failed {
    pub attempt: Attempt,
    pub error: String,
}

/// How the app started: what won, after what failed.
#[derive(Clone, Debug)]
pub struct Start {
    pub choice: Renderer,
    pub attempt: Attempt,
    pub failed: Vec<Failed>,
}

/// What dlli is drawing with, read back from the running renderer.
#[derive(Clone, Debug)]
pub struct Active {
    pub start: Start,
    /// One line for the log, e.g. "DirectX 12 · Intel(R) HD Graphics 620".
    pub summary: String,
    /// Everything known about it, for System info.
    pub details: Vec<(&'static str, String)>,
}

impl Active {
    pub fn read(cc: &eframe::CreationContext<'_>, start: Start) -> Self {
        let mut summary = start.attempt.name().to_owned();
        let mut details = Vec::new();
        if let Some(rs) = &cc.wgpu_render_state {
            let info = rs.adapter.get_info();
            summary = format!("{summary} · {}", info.name);
            if !info.driver_info.is_empty() {
                summary = format!("{summary} · driver {}", info.driver_info);
            }
            details = vec![
                ("Adapter", info.name.clone()),
                ("Backend", info.backend.to_str().to_owned()),
                ("Type", format!("{:?}", info.device_type)),
                (
                    "Vendor:device",
                    format!("{:04X}:{:04X}", info.vendor, info.device),
                ),
                ("Driver", info.driver.clone()),
                ("Driver info", info.driver_info.clone()),
                ("Surface format", format!("{:?}", rs.target_format)),
            ];
        } else if let Some(gl) = &cc.gl {
            use eframe::glow::{self, HasContext as _};
            // SAFETY: plain string queries on eframe's current context.
            let (vendor, renderer, version) = unsafe {
                (
                    gl.get_parameter_string(glow::VENDOR),
                    gl.get_parameter_string(glow::RENDERER),
                    gl.get_parameter_string(glow::VERSION),
                )
            };
            summary = format!("{summary} · {renderer} · {version}");
            details = vec![
                ("GL vendor", vendor),
                ("GL renderer", renderer),
                ("GL version", version),
            ];
        }
        Self {
            start,
            summary,
            details,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_tries_dx12_first_and_never_wgpu_gl() {
        assert_eq!(
            attempts(Renderer::Auto),
            [Attempt::Dx12, Attempt::Vulkan, Attempt::Glow, Attempt::Warp]
        );
    }

    #[test]
    fn a_choice_goes_first_then_the_rest() {
        assert_eq!(
            attempts(Renderer::Gl),
            [Attempt::Glow, Attempt::Dx12, Attempt::Vulkan, Attempt::Warp]
        );
        assert_eq!(attempts(Renderer::Cpu)[0], Attempt::Warp);
        assert_eq!(attempts(Renderer::Cpu).len(), 4);
    }
}
