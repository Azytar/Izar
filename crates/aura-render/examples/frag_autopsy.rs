//! PULSAR fragment-workload autopsy (P01/P05).
//!
//! Every variant draws the same glyph quad geometry (one instance per cell,
//! same vertex positions) and differs only in what the fragment does with the
//! sampled coverage. Variants are diagnostic: `const` and `no-blend` do not
//! render correct glyphs and are never production candidates.
//!
//! Run on the reference hardware:
//! `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/radeon_icd.json cargo run -p aura-render --release --example frag_autopsy`

use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;

use ash::{Entry, vk};
use bytemuck::{Pod, Zeroable};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const CELL_W: u32 = 11;
const CELL_H: u32 = 26;
const WARMUP: usize = 8;
const SAMPLES: usize = 60;

const VERT: &str = r#"#version 460
layout(push_constant) uniform Grid { uint cols; uint rows; float cell_width; float cell_height; } grid;
layout(location = 0) flat out vec2 cell_origin;
layout(location = 1) out vec2 uv;
void main() {
    uint index = gl_InstanceIndex;
    uint glyph = index % 100u;
    vec2 glyph_origin = vec2(float(glyph % 10u) * 12.0, float(glyph / 10u) * 16.0);
    vec2 cell = vec2(index % grid.cols, index / grid.cols);
    vec2 corners[4] = vec2[](vec2(0,0), vec2(1,0), vec2(0,1), vec2(1,1));
    vec2 corner = corners[gl_VertexIndex];
    vec2 origin = cell * vec2(grid.cell_width, grid.cell_height);
    vec2 pixel = origin + corner * vec2(8.0, 14.0);
    gl_Position = vec4(pixel.x * 2.0 / (float(grid.cols) * grid.cell_width) - 1.0,
                       pixel.y * 2.0 / (float(grid.rows) * grid.cell_height) - 1.0, 0.0, 1.0);
    cell_origin = origin;
    uv = (glyph_origin + corner * vec2(8.0, 14.0)) / 1024.0;
}
"#;

const FRAG_CURRENT: &str = r#"#version 460
layout(set = 0, binding = 0) uniform sampler2D atlas;
layout(push_constant) uniform Grid { uint cols; uint rows; float cell_width; float cell_height; } grid;
layout(location = 0) flat in vec2 cell_origin;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 color;
void main() {
    vec2 p = gl_FragCoord.xy;
    if (any(lessThan(p, cell_origin)) || any(greaterThanEqual(p, cell_origin + vec2(grid.cell_width, grid.cell_height)))) discard;
    float alpha = texture(atlas, uv).r;
    color = vec4(vec3(0.847), alpha);
}
"#;

const FRAG_CONST: &str = r#"#version 460
layout(push_constant) uniform Grid { uint cols; uint rows; float cell_width; float cell_height; } grid;
layout(location = 0) flat in vec2 cell_origin;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 color;
void main() {
    vec2 p = gl_FragCoord.xy;
    if (any(lessThan(p, cell_origin)) || any(greaterThanEqual(p, cell_origin + vec2(grid.cell_width, grid.cell_height)))) discard;
    color = vec4(vec3(0.847), 0.5);
}
"#;

const FRAG_SAMPLE: &str = r#"#version 460
layout(set = 0, binding = 0) uniform sampler2D atlas;
layout(push_constant) uniform Grid { uint cols; uint rows; float cell_width; float cell_height; } grid;
layout(location = 0) flat in vec2 cell_origin;
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 color;
void main() {
    vec2 p = gl_FragCoord.xy;
    if (any(lessThan(p, cell_origin)) || any(greaterThanEqual(p, cell_origin + vec2(grid.cell_width, grid.cell_height)))) discard;
    float alpha = texture(atlas, uv).r;
    color = vec4(alpha);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Push {
    cols: u32,
    rows: u32,
    cell_width: f32,
    cell_height: f32,
}

struct Variant {
    name: &'static str,
    frag: &'static str,
    blend: bool,
    bind_atlas: bool,
}

fn compile(source: &str, stage: &str, path: &PathBuf) {
    std::fs::write(path, source).expect("write shader");
    let status = Command::new("glslc")
        .arg("--target-env=vulkan1.3")
        .arg(format!("-fshader-stage={stage}"))
        .arg(path)
        .arg("-o")
        .arg(path.with_extension("spv"))
        .status()
        .expect("run glslc");
    assert!(status.success(), "glslc failed for {path:?}");
}

fn main() {
    // The example owns every Vulkan object it creates and uses them
    // single-threaded until process exit; `run` keeps its own unsafe blocks.
    run();
}

fn run() {
    unsafe {
        // SAFETY: every ash call below operates on handles this function created
        // and keeps alive; nothing is shared across threads.
        let dir = std::env::temp_dir().join("pulsar-frag");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let vert = dir.join("frag_autopsy.vert");
        compile(VERT, "vertex", &vert);
        let entry = Entry::load().expect("vulkan loader");
        let app = CString::new("frag_autopsy").unwrap();
        let app_info = vk::ApplicationInfo::default()
            .application_name(&app)
            .api_version(vk::API_VERSION_1_3);
        let instance_info = vk::InstanceCreateInfo::default().application_info(&app_info);
        let instance = entry
            .create_instance(&instance_info, None)
            .expect("instance");
        let physical = instance.enumerate_physical_devices().expect("devices")[0];
        let queue_family = instance
            .get_physical_device_queue_family_properties(physical)
            .iter()
            .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .expect("graphics queue") as u32;
        let priority = [1.0f32];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priority)];
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .push_next(&mut features13);
        let device = instance
            .create_device(physical, &device_info, None)
            .expect("device");
        let queue = device.get_device_queue(queue_family, 0);

        let format = vk::Format::R8G8B8A8_UNORM;
        // Target.
        let image_info = vk::ImageCreateInfo::default()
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
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = device.create_image(&image_info, None).expect("image");
        let requirements = device.get_image_memory_requirements(image);
        let properties = instance.get_physical_device_memory_properties(physical);
        let memory_type = (0..properties.memory_type_count)
            .find(|&index| {
                requirements.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .expect("memory type");
        let allocate = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type);
        let memory = device.allocate_memory(&allocate, None).expect("memory");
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

        // Atlas: 1024x1024 R8 filled with a checkerboard-ish mask.
        let atlas_format = vk::Format::R8_UNORM;
        let atlas_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(atlas_format)
            .extent(vk::Extent3D {
                width: 1024,
                height: 1024,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let atlas = device.create_image(&atlas_info, None).expect("atlas");
        let atlas_req = device.get_image_memory_requirements(atlas);
        let atlas_type = (0..properties.memory_type_count)
            .find(|&index| {
                atlas_req.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .expect("atlas memory type");
        let atlas_alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(atlas_req.size)
            .memory_type_index(atlas_type);
        let atlas_memory = device
            .allocate_memory(&atlas_alloc, None)
            .expect("atlas memory");
        device
            .bind_image_memory(atlas, atlas_memory, 0)
            .expect("atlas bind");
        // A realistic atlas: 100 glyphs packed 10 per shelf row, each an 8x14
        // mask, so every quad samples inside one small neighbourhood.
        let mut pixels = vec![0u8; 1024 * 1024];
        for glyph in 0..100usize {
            let gx = (glyph % 10) * 12;
            let gy = (glyph / 10) * 16;
            for y in 0..14 {
                for x in 0..8 {
                    let value = if (x + y) % 5 == 0 {
                        40
                    } else {
                        220 - (x as u8) * 10
                    };
                    pixels[(gy + y) * 1024 + gx + x] = value;
                }
            }
        }
        let staging_info = vk::BufferCreateInfo::default()
            .size(pixels.len() as u64)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC);
        let staging = device.create_buffer(&staging_info, None).expect("staging");
        let staging_req = device.get_buffer_memory_requirements(staging);
        let staging_type = (0..properties.memory_type_count)
            .find(|&index| {
                staging_req.memory_type_bits & (1 << index) != 0
                    && properties.memory_types[index as usize]
                        .property_flags
                        .contains(
                            vk::MemoryPropertyFlags::HOST_VISIBLE
                                | vk::MemoryPropertyFlags::HOST_COHERENT,
                        )
            })
            .expect("staging type");
        let staging_alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(staging_req.size)
            .memory_type_index(staging_type);
        let staging_memory = device
            .allocate_memory(&staging_alloc, None)
            .expect("staging memory");
        device
            .bind_buffer_memory(staging, staging_memory, 0)
            .expect("staging bind");
        let mapped = device
            .map_memory(
                staging_memory,
                0,
                pixels.len() as u64,
                vk::MemoryMapFlags::empty(),
            )
            .expect("map") as *mut u8;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), mapped, pixels.len());
        device.unmap_memory(staging_memory);
        let atlas_view = device
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(atlas)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(atlas_format)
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

        // Upload the atlas and clear the target.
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
            .image(atlas)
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
            atlas,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: 1024,
                    height: 1024,
                    depth: 1,
                })],
        );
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
        let submit = [vk::SubmitInfo::default().command_buffers(&commands)];
        device
            .queue_submit(queue, &submit, vk::Fence::null())
            .expect("submit");
        device.queue_wait_idle(queue).expect("idle");

        let descriptor_layout = device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&[
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(0)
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
                    .pool_sizes(&[vk::DescriptorPoolSize {
                        ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                        descriptor_count: 1,
                    }]),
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
        let image_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(atlas_view)
            .sampler(sampler)];
        device.update_descriptor_sets(
            &[vk::WriteDescriptorSet::default()
                .dst_set(descriptor)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&image_info)],
            &[],
        );
        let pipeline_layout = device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&[descriptor_layout])
                    .push_constant_ranges(&[vk::PushConstantRange::default()
                        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                        .offset(0)
                        .size(std::mem::size_of::<Push>() as u32)]),
                None,
            )
            .expect("pipeline layout");

        let vert_spv = std::fs::read(vert.with_extension("spv")).expect("vert spv");
        let variants = [
            Variant {
                name: "current",
                frag: FRAG_CURRENT,
                blend: true,
                bind_atlas: true,
            },
            Variant {
                name: "sample-no-blend",
                frag: FRAG_SAMPLE,
                blend: false,
                bind_atlas: true,
            },
            Variant {
                name: "sample-alpha-blend",
                frag: FRAG_SAMPLE,
                blend: true,
                bind_atlas: true,
            },
            Variant {
                name: "constant-no-blend",
                frag: FRAG_CONST,
                blend: false,
                bind_atlas: false,
            },
            Variant {
                name: "constant-alpha-blend",
                frag: FRAG_CONST,
                blend: true,
                bind_atlas: false,
            },
        ];
        let mut pipelines = Vec::new();
        for variant in &variants {
            let frag_path = dir.join(format!("{}.frag", variant.name));
            compile(variant.frag, "fragment", &frag_path);
            let vert_words =
                ash::util::read_spv(&mut std::io::Cursor::new(&vert_spv)).expect("spv");
            let frag_bytes = std::fs::read(frag_path.with_extension("spv")).expect("frag spv");
            let frag_words =
                ash::util::read_spv(&mut std::io::Cursor::new(frag_bytes)).expect("spv");
            let vert_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&vert_words),
                    None,
                )
                .expect("vert module");
            let frag_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&frag_words),
                    None,
                )
                .expect("frag module");
            let entry_point = CString::new("main").unwrap();
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vert_module)
                    .name(&entry_point),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(frag_module)
                    .name(&entry_point),
            ];
            let blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(variant.blend)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic =
                vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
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
                .layout(pipeline_layout)
                .push_next(&mut rendering)];
            let pipeline = device
                .create_graphics_pipelines(vk::PipelineCache::null(), &info, None)
                .expect("pipeline")[0];
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
            pipelines.push((variant, pipeline));
        }

        // Timestamp queries.
        let timestamp_bits = instance.get_physical_device_queue_family_properties(physical)
            [queue_family as usize]
            .timestamp_valid_bits;
        let timestamp_period = instance
            .get_physical_device_properties(physical)
            .limits
            .timestamp_period as f64;
        let pool_info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(2);
        let query_pool = device
            .create_query_pool(&pool_info, None)
            .expect("query pool");
        println!(
            "frag_autopsy {WIDTH}x{HEIGHT}, {}x{} cells ({} instances), timestamp bits {timestamp_bits}, period {timestamp_period} ns",
            WIDTH / CELL_W,
            HEIGHT / CELL_H,
            (WIDTH / CELL_W) * (HEIGHT / CELL_H)
        );

        let cols = WIDTH / CELL_W;
        let rows = HEIGHT / CELL_H;
        for (variant, pipeline) in &pipelines {
            let mut samples = Vec::with_capacity(SAMPLES);
            for sample in 0..WARMUP + SAMPLES {
                device
                    .reset_command_buffer(command, vk::CommandBufferResetFlags::empty())
                    .expect("reset");
                device
                    .begin_command_buffer(command, &vk::CommandBufferBeginInfo::default())
                    .expect("begin");
                device.cmd_reset_query_pool(command, query_pool, 0, 2);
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
                let rendering_info = vk::RenderingInfo::default()
                    .render_area(vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent: vk::Extent2D {
                            width: WIDTH,
                            height: HEIGHT,
                        },
                    })
                    .layer_count(1)
                    .color_attachments(&color);
                device.cmd_begin_rendering(command, &rendering_info);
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
                if variant.bind_atlas {
                    device.cmd_bind_descriptor_sets(
                        command,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipeline_layout,
                        0,
                        &[descriptor],
                        &[],
                    );
                }
                let push = Push {
                    cols,
                    rows,
                    cell_width: CELL_W as f32,
                    cell_height: CELL_H as f32,
                };
                device.cmd_push_constants(
                    command,
                    pipeline_layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytemuck::bytes_of(&push),
                );
                device.cmd_draw(command, 4, cols * rows, 0, 0);
                device.cmd_end_rendering(command);
                device.cmd_write_timestamp(
                    command,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    query_pool,
                    1,
                );
                device.end_command_buffer(command).expect("end");
                let commands = [command];
                let submit = [vk::SubmitInfo::default().command_buffers(&commands)];
                device
                    .queue_submit(queue, &submit, vk::Fence::null())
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
            samples.sort_by(f64::total_cmp);
            let p50 = samples[samples.len() / 2];
            println!(
                "{:<24} blend={:<5} atlas={:<5} gpu_render={p50:>8.1} us",
                variant.name, variant.blend, variant.bind_atlas
            );
        }
    }
}
