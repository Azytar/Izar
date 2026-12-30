//! PULSAR text-pipeline autopsy (P01/P04/P05).
//!
//! Drives the real `text.vert`/`text.frag` shaders (compiled from the same
//! sources the renderer embeds) with real cell and glyph data produced by
//! `izar-text` and `izar-core`, and measures each variant with GPU timestamp
//! queries and, when the device supports it, pipeline statistics queries
//! (fragment shader invocations, primitives, vertices).
//!
//! Variants differ from `production` only in the fragment stage, except
//! `retained-*` which replace the per-instance cell lookup with a per-row
//! instance buffer (one buffer entry per row, not per cell). Diagnostic
//! variants (`no-sample`, `opaque`) do not render correct glyphs.
//!
//! Run on the reference hardware:
//! `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/radeon_icd.json cargo run -p izar-render --release --example text_autopsy`

use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;

use ash::{Entry, vk};
use bytemuck::{Pod, Zeroable};
use izar_core::Terminal;
use izar_text::Font;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const FONT_SIZE: f32 = 18.0;
const WARMUP: usize = 8;
const SAMPLES: usize = 60;
const ATLAS: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct GpuCell {
    glyph: u32,
    fg: u32,
    bg: u32,
    flags: u32,
    underline_color: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Pod, Zeroable)]
struct GpuGlyph {
    uv: [f32; 4],
    size_bearing: [f32; 4],
    bearing_advance: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct PushGrid {
    cols: u32,
    rows: u32,
    cell_width: f32,
    cell_height: f32,
    ascent: f32,
    offset_x: i32,
    offset_y: i32,
    cursor: u32,
    cursor_visible: u32,
    selection_start: u32,
    selection_end: u32,
    cursor_style: u32,
    selection_color: u32,
    padding_x: u32,
    padding_y: u32,
    cursor_color: u32,
    background_color: u32,
    background_dense: u32,
}

struct Variant {
    name: &'static str,
    frag: String,
    retained: bool,
}

fn compile(source: &str, stage: &str, path: &PathBuf) -> PathBuf {
    std::fs::write(path, source).expect("write shader");
    let output = path.with_extension("spv");
    let status = Command::new("glslc")
        .arg("--target-env=vulkan1.3")
        .arg(format!("-fshader-stage={stage}"))
        .arg("-I")
        .arg("shaders")
        .arg(path)
        .arg("-o")
        .arg(&output)
        .status()
        .expect("run glslc");
    assert!(status.success(), "glslc failed for {path:?}");
    output
}

/// The retained vertex shader: one instance per row. Each vertex loads the
/// row's cells for its four corners and emits one vertex per cell column
/// through an index buffer of cell indices (drawn as one strip per row).
const RETAINED_VERT: &str = r#"#version 460
// One instance per row; each instance draws 4 * cols vertices, two per cell
// (a degenerate-free triangle strip of quads via gl_VertexIndex).
struct Cell { uint glyph; uint fg; uint bg; uint flags; uint underline_color; };
layout(set = 0, binding = 1, std430) readonly buffer Cells { Cell cells[]; };
struct Glyph { vec4 uv; vec4 size_bearing; vec4 bearing_advance; };
layout(set = 0, binding = 2, std430) readonly buffer Glyphs { Glyph glyphs[]; };
layout(push_constant) uniform Grid { uint cols; uint rows; float cell_width; float cell_height; float ascent; int offset_x; int offset_y; uint cursor; uint cursor_visible; uint selection_start; uint selection_end; uint cursor_style; uint selection_color; uint padding_x; uint padding_y; uint cursor_color; uint background_color; uint background_dense; } grid;
layout(location = 0) out vec2 uv;
layout(location = 1) flat out uint fg;
layout(location = 2) flat out uint visible;
layout(location = 3) flat out uint color_flag;
layout(location = 4) flat out vec4 cell_bounds;
layout(location = 5) flat out uint graphic;
layout(location = 6) flat out float dim_factor;
void main() {
    uint row = gl_InstanceIndex;
    uint quad = gl_VertexIndex / 4u;
    uint corner_index = gl_VertexIndex % 4u;
    uint col = quad;
    uint index = row * grid.cols + col;
    Cell cell = cells[index];
    vec2 cell_origin = vec2(grid.padding_x, grid.padding_y) + vec2(col, row) * vec2(grid.cell_width, grid.cell_height);
    float span = (cell.flags & 1u) != 0u ? 2.0 : 1.0;
    cell_bounds = vec4(cell_origin, cell_origin + vec2(span * grid.cell_width, grid.cell_height));
    visible = cell.glyph == 0xffffffffu || (cell.flags & 256u) != 0u ? 0u : 1u;
    if (visible == 0u) {
        gl_Position = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    graphic = (cell.glyph & 0x80000000u) != 0u ? cell.glyph & 0x7fffffffu : 0u;
    Glyph glyph = glyphs[graphic != 0u ? 0u : cell.glyph];
    vec2 corners[4] = vec2[](vec2(0,0), vec2(1,0), vec2(0,1), vec2(1,1));
    vec2 corner = corners[corner_index];
    vec2 origin = vec2(float(col) * grid.cell_width + glyph.size_bearing.z + float(grid.offset_x),
                       float(row) * grid.cell_height + grid.ascent - glyph.size_bearing.w + float(grid.offset_y));
    vec2 pixel = origin + corner * glyph.size_bearing.xy;
    gl_Position = vec4(pixel.x * 2.0 / (float(grid.cols) * grid.cell_width) - 1.0,
                       pixel.y * 2.0 / (float(grid.rows) * grid.cell_height) - 1.0, 0.0, 1.0);
    uv = mix(glyph.uv.xy, glyph.uv.zw, corner);
    fg = (cell.flags & 64u) != 0u ? cell.bg : cell.fg;
    dim_factor = (cell.flags & 128u) != 0u ? 0.5 : 1.0;
    if (dim_factor < 1.0) fg = (fg & 0x00fefefeu) >> 1u;
    color_flag = uint(glyph.bearing_advance.w + 0.5);
}
"#;

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let index = (values.len() * percent).div_ceil(100).saturating_sub(1);
    values[index.min(values.len() - 1)]
}

fn main() {
    // SAFETY: the example owns every Vulkan object it creates and uses them
    // single-threaded until process exit.
    unsafe { run() };
}

unsafe fn run() {
    // SAFETY: every ash call below operates on handles this function created
    // and keeps alive; nothing is shared across threads.
    unsafe {
        let dir = std::env::temp_dir().join("pulsar-text");
        std::fs::create_dir_all(&dir).expect("temp dir");

        // Real terminal content and real glyph metadata.
        let mut font = Font::load(None, FONT_SIZE).expect("font");
        let metrics = font.metrics();
        let cols = (WIDTH / metrics.width.max(1)) as usize;
        let rows = (HEIGHT / metrics.height.max(1)) as usize;
        let mut terminal = Terminal::new(cols, rows).expect("terminal");
        terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
        for row in 0..rows {
            terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
            terminal.process("A".repeat(cols).as_bytes());
        }
        let count = cols * rows;
        let mut cells = vec![GpuCell::default(); count];
        let mut glyphs = vec![GpuGlyph::default()];
        for row in 0..rows {
            for col in 0..cols {
                let cell = terminal.viewport_cell(row, col).unwrap();
                let ch = char::from_u32(cell.content).unwrap_or(' ');
                let (glyph, info, _) = font.glyph(ch, false, false).expect("glyph");
                if glyphs.len() <= glyph as usize {
                    glyphs.resize(glyph as usize + 1, GpuGlyph::default());
                }
                glyphs[glyph as usize] = GpuGlyph {
                    uv: [
                        info.uv_min[0],
                        info.uv_min[1],
                        info.uv_max[0],
                        info.uv_max[1],
                    ],
                    size_bearing: [info.size[0], info.size[1], info.bearing[0], info.bearing[1]],
                    bearing_advance: [info.bearing[0], info.bearing[1], info.advance, 0.0],
                };
                cells[row * cols + col] = GpuCell {
                    glyph,
                    fg: 0x00d8d8d8,
                    bg: 0x00181818,
                    flags: 0,
                    underline_color: u32::MAX,
                };
            }
        }
        let atlas_pixels = font.atlas_pixels().to_vec();

        let vert_path = compile(
            &std::fs::read_to_string("shaders/text.vert").expect("text.vert"),
            "vertex",
            &dir.join("text.vert"),
        );
        let retained_vert_path = compile(RETAINED_VERT, "vertex", &dir.join("retained.vert"));
        let production_frag = std::fs::read_to_string("shaders/text.frag").expect("text.frag");

        let variants = [
            Variant { name: "production", frag: production_frag.clone(), retained: false },
            Variant {
                name: "no-bounds-check",
                frag: production_frag.replace(
                    "if (visible == 0u || any(lessThan(p, cell_bounds.xy)) || any(greaterThanEqual(p, cell_bounds.zw))) discard;",
                    "if (visible == 0u) discard;",
                ),
                retained: false,
            },
            Variant {
                name: "no-sample",
                frag: production_frag.replace(
                    "float alpha = texture(atlas, uv).r;",
                    "float alpha = 0.5;",
                ),
                retained: false,
            },
            Variant {
                name: "opaque",
                frag: production_frag.replace(
                    "float alpha = texture(atlas, uv).r;",
                    "float alpha = 1.0;",
                ),
                retained: false,
            },
            Variant { name: "retained-verts", frag: production_frag.clone(), retained: true },
        ];
        for variant in &variants {
            if variant.name == "no-bounds-check"
                || variant.name == "no-sample"
                || variant.name == "opaque"
            {
                assert!(
                    variant.frag != production_frag,
                    "{} replacement missed",
                    variant.name
                );
            }
        }

        // Vulkan setup.
        let entry = Entry::load().expect("vulkan loader");
        let app = CString::new("text_autopsy").unwrap();
        let app_info = vk::ApplicationInfo::default()
            .application_name(&app)
            .api_version(vk::API_VERSION_1_3);
        let instance = entry
            .create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app_info),
                None,
            )
            .expect("instance");
        let physical = instance.enumerate_physical_devices().expect("devices")[0];
        let queue_family = instance
            .get_physical_device_queue_family_properties(physical)
            .iter()
            .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .expect("graphics queue") as u32;
        let mut stats_features =
            vk::PhysicalDeviceFeatures::default().pipeline_statistics_query(true);
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let priority = [1.0f32];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priority)];
        let device = instance
            .create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_features(&stats_features)
                    .push_next(&mut features13),
                None,
            )
            .expect("device");
        let _ = &mut stats_features;
        let queue = device.get_device_queue(queue_family, 0);
        let format = vk::Format::R8G8B8A8_UNORM;

        // Target image.
        let image = device
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: WIDTH,
                        height: HEIGHT,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
            .expect("image");
        let properties = instance.get_physical_device_memory_properties(physical);
        let requirements = device.get_image_memory_requirements(image);
        let memory_type = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .expect("memory type");
        let memory = device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .expect("memory");
        device.bind_image_memory(image, memory, 0).expect("bind");
        let view = device
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )
            .expect("view");

        // Atlas.
        let atlas = create_r8_image(&device, &properties, ATLAS);
        let atlas_memory = bind(&device, &properties, atlas);
        let _ = &atlas_memory;
        upload_r8(
            &device,
            &queue,
            queue_family,
            &properties,
            atlas,
            &atlas_pixels,
        );
        let atlas_view = device
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(atlas)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::R8_UNORM)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )
            .expect("atlas view");
        let sampler = device
            .create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )
            .expect("sampler");

        // Storage buffers.
        let cell_buffer = create_storage(&device, &properties, bytemuck::cast_slice(&cells));
        let glyph_buffer = create_storage(&device, &properties, bytemuck::cast_slice(&glyphs));

        let descriptor_layout = device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&[
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(1)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::VERTEX),
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(2)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::VERTEX),
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(3)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(4)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                ]),
                None,
            )
            .expect("descriptor layout");
        let descriptor_pool = device
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&[
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::STORAGE_BUFFER,
                            descriptor_count: 2,
                        },
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                            descriptor_count: 2,
                        },
                    ]),
                None,
            )
            .expect("descriptor pool");
        let descriptor = device
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&[descriptor_layout]),
            )
            .expect("descriptor")[0];
        let cell_info = [vk::DescriptorBufferInfo::default()
            .buffer(cell_buffer)
            .range(vk::WHOLE_SIZE)];
        let glyph_info = [vk::DescriptorBufferInfo::default()
            .buffer(glyph_buffer)
            .range(vk::WHOLE_SIZE)];
        let atlas_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(atlas_view)
            .sampler(sampler)];
        device.update_descriptor_sets(
            &[
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&cell_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor)
                    .dst_binding(2)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&glyph_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor)
                    .dst_binding(3)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&atlas_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor)
                    .dst_binding(4)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&atlas_info),
            ],
            &[],
        );
        let pipeline_layout = device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&[descriptor_layout])
                    .push_constant_ranges(&[vk::PushConstantRange::default()
                        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                        .offset(0)
                        .size(std::mem::size_of::<PushGrid>() as u32)]),
                None,
            )
            .expect("pipeline layout");

        let mut pipelines = Vec::new();
        for variant in &variants {
            let frag_path = compile(
                &variant.frag,
                "fragment",
                &dir.join(format!("{}.frag", variant.name)),
            );
            let vert_spv = if variant.retained {
                &retained_vert_path
            } else {
                &vert_path
            };
            let pipeline = create_text_pipeline(
                &device,
                pipeline_layout,
                format,
                &std::fs::read(vert_spv).expect("vert spv"),
                &std::fs::read(frag_path).expect("frag spv"),
            );
            pipelines.push((variant, pipeline));
        }

        let query_pool = device
            .create_query_pool(
                &vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::TIMESTAMP)
                    .query_count(2),
                None,
            )
            .expect("timestamp pool");
        let stats_flags = vk::QueryPipelineStatisticFlags::INPUT_ASSEMBLY_VERTICES
            | vk::QueryPipelineStatisticFlags::INPUT_ASSEMBLY_PRIMITIVES
            | vk::QueryPipelineStatisticFlags::VERTEX_SHADER_INVOCATIONS
            | vk::QueryPipelineStatisticFlags::CLIPPING_INVOCATIONS
            | vk::QueryPipelineStatisticFlags::CLIPPING_PRIMITIVES
            | vk::QueryPipelineStatisticFlags::FRAGMENT_SHADER_INVOCATIONS;
        let stats_pool = device
            .create_query_pool(
                &vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::PIPELINE_STATISTICS)
                    .query_count(1)
                    .pipeline_statistics(stats_flags),
                None,
            )
            .expect("stats pool");
        let timestamp_period = instance
            .get_physical_device_properties(physical)
            .limits
            .timestamp_period as f64;
        let pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(queue_family),
                None,
            )
            .expect("pool");
        let command = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )
            .expect("command")[0];
        // Transition the target once; each frame re-enters via UNDEFINED.
        let to_sample = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image(atlas)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )];
        let begin = vk::CommandBufferBeginInfo::default();
        device.begin_command_buffer(command, &begin).expect("begin");
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &to_sample,
        );
        device.end_command_buffer(command).expect("end");
        let commands = [command];
        device
            .queue_submit(
                queue,
                &[vk::SubmitInfo::default().command_buffers(&commands)],
                vk::Fence::null(),
            )
            .expect("submit");
        device.queue_wait_idle(queue).expect("idle");

        let push = PushGrid {
            cols: cols as u32,
            rows: rows as u32,
            cell_width: metrics.width as f32,
            cell_height: metrics.height as f32,
            ascent: metrics.ascent as f32,
            padding_x: 0,
            padding_y: 0,
            cursor: u32::MAX,
            cursor_visible: 0,
            selection_start: u32::MAX,
            selection_end: u32::MAX,
            cursor_color: u32::MAX,
            background_color: 0x00181818,
            ..Default::default()
        };
        println!(
            "text_autopsy {WIDTH}x{HEIGHT} {cols}x{rows} cells, font {FONT_SIZE}px, timestamp period {timestamp_period} ns"
        );
        println!(
            "{:<18} {:>10} {:>12} {:>12} {:>12} {:>10}",
            "variant", "gpu_us", "frag_invoc", "primitives", "vertices", "inv/glyph"
        );
        for (variant, pipeline) in &pipelines {
            let mut samples = Vec::with_capacity(SAMPLES);
            for sample in 0..WARMUP + SAMPLES {
                device
                    .reset_command_buffer(command, vk::CommandBufferResetFlags::empty())
                    .expect("reset");
                device.begin_command_buffer(command, &begin).expect("begin");
                device.cmd_reset_query_pool(command, query_pool, 0, 2);
                device.cmd_reset_query_pool(command, stats_pool, 0, 1);
                device.cmd_write_timestamp(
                    command,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    query_pool,
                    0,
                );
                let to_color = [vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .image(image)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    )];
                device.cmd_pipeline_barrier(
                    command,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &to_color,
                );
                let color = [vk::RenderingAttachmentInfo::default()
                    .image_view(view)
                    .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .load_op(vk::AttachmentLoadOp::CLEAR)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .clear_value(vk::ClearValue {
                        color: vk::ClearColorValue {
                            float32: [0.094, 0.094, 0.094, 1.0],
                        },
                    })];
                let rendering = vk::RenderingInfo::default()
                    .render_area(vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent: vk::Extent2D {
                            width: WIDTH,
                            height: HEIGHT,
                        },
                    })
                    .layer_count(1)
                    .color_attachments(&color);
                device.cmd_begin_rendering(command, &rendering);
                device.cmd_set_viewport(
                    command,
                    0,
                    &[vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: WIDTH as f32,
                        height: HEIGHT as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    }],
                );
                device.cmd_set_scissor(
                    command,
                    0,
                    &[vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent: vk::Extent2D {
                            width: WIDTH,
                            height: HEIGHT,
                        },
                    }],
                );
                device.cmd_bind_pipeline(command, vk::PipelineBindPoint::GRAPHICS, *pipeline);
                device.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipeline_layout,
                    0,
                    &[descriptor],
                    &[],
                );
                device.cmd_push_constants(
                    command,
                    pipeline_layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytemuck::bytes_of(&push),
                );
                device.cmd_begin_query(command, stats_pool, 0, vk::QueryControlFlags::empty());
                if variant.retained {
                    device.cmd_draw(command, (4 * cols) as u32, rows as u32, 0, 0);
                } else {
                    device.cmd_draw(command, 4, count as u32, 0, 0);
                }
                device.cmd_end_query(command, stats_pool, 0);
                device.cmd_end_rendering(command);
                device.cmd_write_timestamp(
                    command,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    query_pool,
                    1,
                );
                device.end_command_buffer(command).expect("end");
                device
                    .queue_submit(
                        queue,
                        &[vk::SubmitInfo::default().command_buffers(&commands)],
                        vk::Fence::null(),
                    )
                    .expect("submit");
                device.queue_wait_idle(queue).expect("idle");
                let mut data = [0u64; 2];
                device
                    .get_query_pool_results(query_pool, 0, &mut data, vk::QueryResultFlags::TYPE_64)
                    .expect("results");
                if sample >= WARMUP && data[1] > data[0] {
                    samples.push((data[1] - data[0]) as f64 * timestamp_period / 1e3);
                }
            }
            let mut stats = [0u64; 6];
            let stats_ok = device
                .get_query_pool_results(
                    stats_pool,
                    0,
                    &mut stats,
                    vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT,
                )
                .is_ok();
            samples.sort_by(f64::total_cmp);
            let p50 = percentile(&mut samples, 50);
            if stats_ok {
                println!(
                    "{:<18} {:>10.1} {:>12} {:>12} {:>12} {:>10.2}",
                    variant.name,
                    p50,
                    stats[5],
                    stats[1],
                    stats[0],
                    stats[5] as f64 / count as f64
                );
            } else {
                println!(
                    "{:<18} {:>10.1} {:>12}",
                    variant.name, p50, "stats unavailable"
                );
            }
        }
    }
}

fn create_r8_image(
    device: &ash::Device,
    _properties: &vk::PhysicalDeviceMemoryProperties,
    size: u32,
) -> vk::Image {
    unsafe {
        device
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8_UNORM)
                    .extent(vk::Extent3D {
                        width: size,
                        height: size,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
            .expect("atlas")
    }
}

fn bind(
    device: &ash::Device,
    properties: &vk::PhysicalDeviceMemoryProperties,
    image: vk::Image,
) -> vk::DeviceMemory {
    unsafe {
        let requirements = device.get_image_memory_requirements(image);
        let memory_type = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .expect("memory type");
        let memory = device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .expect("memory");
        device.bind_image_memory(image, memory, 0).expect("bind");
        memory
    }
}

fn upload_r8(
    device: &ash::Device,
    queue: &vk::Queue,
    queue_family: u32,
    properties: &vk::PhysicalDeviceMemoryProperties,
    image: vk::Image,
    pixels: &[u8],
) {
    unsafe {
        let staging = create_host_buffer(device, properties, pixels);
        let pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(queue_family),
                None,
            )
            .expect("pool");
        let command = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )
            .expect("command")[0];
        device
            .begin_command_buffer(command, &vk::CommandBufferBeginInfo::default())
            .expect("begin");
        let to_transfer = [vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .image(image)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )];
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &to_transfer,
        );
        device.cmd_copy_buffer_to_image(
            command,
            staging,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: ATLAS,
                    height: ATLAS,
                    depth: 1,
                })],
        );
        device.end_command_buffer(command).expect("end");
        let commands = [command];
        device
            .queue_submit(
                *queue,
                &[vk::SubmitInfo::default().command_buffers(&commands)],
                vk::Fence::null(),
            )
            .expect("submit");
        device.queue_wait_idle(*queue).expect("idle");
        device.destroy_command_pool(pool, None);
    }
}

fn create_host_buffer(
    device: &ash::Device,
    properties: &vk::PhysicalDeviceMemoryProperties,
    data: &[u8],
) -> vk::Buffer {
    unsafe {
        let buffer = device
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(data.len() as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC),
                None,
            )
            .expect("staging");
        let requirements = device.get_buffer_memory_requirements(buffer);
        let memory_type = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(
                            vk::MemoryPropertyFlags::HOST_VISIBLE
                                | vk::MemoryPropertyFlags::HOST_COHERENT,
                        )
            })
            .expect("staging type");
        let memory = device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .expect("staging memory");
        device.bind_buffer_memory(buffer, memory, 0).expect("bind");
        let mapped = device
            .map_memory(memory, 0, data.len() as u64, vk::MemoryMapFlags::empty())
            .expect("map") as *mut u8;
        std::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len());
        device.unmap_memory(memory);
        buffer
    }
}

fn create_storage(
    device: &ash::Device,
    properties: &vk::PhysicalDeviceMemoryProperties,
    data: &[u8],
) -> vk::Buffer {
    unsafe {
        let buffer = device
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(data.len() as u64)
                    .usage(
                        vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                    ),
                None,
            )
            .expect("storage");
        let requirements = device.get_buffer_memory_requirements(buffer);
        let memory_type = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(
                            vk::MemoryPropertyFlags::HOST_VISIBLE
                                | vk::MemoryPropertyFlags::HOST_COHERENT,
                        )
            })
            .expect("storage type");
        let memory = device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .expect("storage memory");
        device.bind_buffer_memory(buffer, memory, 0).expect("bind");
        let mapped = device
            .map_memory(memory, 0, data.len() as u64, vk::MemoryMapFlags::empty())
            .expect("map") as *mut u8;
        std::ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len());
        device.unmap_memory(memory);
        buffer
    }
}

fn create_text_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    format: vk::Format,
    vert_bytes: &[u8],
    frag_bytes: &[u8],
) -> vk::Pipeline {
    unsafe {
        let vert_words =
            ash::util::read_spv(&mut std::io::Cursor::new(vert_bytes)).expect("vert spv");
        let frag_words =
            ash::util::read_spv(&mut std::io::Cursor::new(frag_bytes)).expect("frag spv");
        let vert = device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&vert_words),
                None,
            )
            .expect("vert module");
        let frag = device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&frag_words),
                None,
            )
            .expect("frag module");
        let entry = CString::new("main").unwrap();
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert)
                .name(&entry),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag)
                .name(&entry),
        ];
        let blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let formats = [format];
        let mut rendering =
            vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blend_state =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachment);
        let info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .color_blend_state(&blend_state)
            .dynamic_state(&dynamic)
            .layout(layout)
            .push_next(&mut rendering)];
        let pipeline = device
            .create_graphics_pipelines(vk::PipelineCache::null(), &info, None)
            .expect("pipeline")[0];
        device.destroy_shader_module(vert, None);
        device.destroy_shader_module(frag, None);
        pipeline
    }
}
