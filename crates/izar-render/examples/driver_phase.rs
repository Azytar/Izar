//! Phase-separated Vulkan driver probe: times and memory-samples each
//! Vulkan stage (loader entry, instance, device, pipelines, first submit,
//! steady frames, readback, teardown) for one driver selected exclusively
//! by the caller's `VK_DRIVER_FILES`.
//!
//! With `--mode readback` a persistent host-visible staging buffer is
//! reused; `--mode perframe-alloc` allocates and destroys the staging
//! buffer every frame (the shape of Izar's offscreen readback);
//! `--mode no-readback` only submits and waits on fences.
//!
//! Shader SPIR-V paths come from `PHASE_VERT_SPV` / `PHASE_FRAG_SPV`
//! (fullscreen-triangle shaders; regenerate with `glslc`).
//! Usage: `driver_phase [--width N] [--height N] [--frames N] [--mode M]`

use ash::{Device, Entry, Instance, vk};
use std::ffi::CString;
use std::time::Instant;

fn err(context: &str) -> impl Fn(vk::Result) -> String {
    let context = context.to_owned();
    move |result| format!("{context}: {result:?}")
}

fn mem_sample(label: &str) -> serde_helper::Sample {
    serde_helper::sample(label)
}

mod serde_helper {
    use std::collections::HashMap;

    #[derive(Debug)]
    pub struct Sample {
        pub label: String,
        pub rss_kib: u64,
        pub pss_kib: u64,
        pub private_kib: u64,
        pub hwm_kib: u64,
        pub threads: u64,
        pub anon_rss_kib: u64,
        pub file_rss_kib: u64,
        pub shmem_rss_kib: u64,
        pub top_vmas: Vec<(u64, String)>,
    }

    fn rollup() -> HashMap<String, u64> {
        let mut map = HashMap::new();
        if let Ok(text) = std::fs::read_to_string("/proc/self/smaps_rollup") {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                if let (Some(key), Some(value)) = (parts.next(), parts.next())
                    && let Ok(value) = value.parse::<u64>()
                {
                    map.insert(key.trim_end_matches(':').to_owned(), value);
                }
            }
        }
        map
    }

    pub fn sample(label: &str) -> Sample {
        let roll = rollup();
        let get = |key: &str| roll.get(key).copied().unwrap_or(0);
        let mut hwm = 0u64;
        let mut threads = 0u64;
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmHWM:") {
                    hwm = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                }
                if let Some(rest) = line.strip_prefix("Threads:") {
                    threads = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                }
            }
        }
        let (anon, file, shmem, top) = vma_stats();
        Sample {
            label: label.to_owned(),
            rss_kib: get("Rss"),
            pss_kib: get("Pss"),
            private_kib: get("Private_Clean") + get("Private_Dirty"),
            hwm_kib: hwm,
            threads,
            anon_rss_kib: anon,
            file_rss_kib: file,
            shmem_rss_kib: shmem,
            top_vmas: top,
        }
    }

    fn vma_stats() -> (u64, u64, u64, Vec<(u64, String)>) {
        let Ok(text) = std::fs::read_to_string("/proc/self/smaps") else {
            return (0, 0, 0, Vec::new());
        };
        let mut anon = 0u64;
        let mut file = 0u64;
        let mut shmem = 0u64;
        let mut vmas: Vec<(u64, String)> = Vec::new();
        let mut current_rss = 0u64;
        let mut current_name = String::new();
        for line in text.lines() {
            let is_header = line.len() > 20
                && line
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_hexdigit())
                && line.contains("---");
            if is_header {
                if current_rss > 0 {
                    vmas.push((current_rss, std::mem::take(&mut current_name)));
                }
                current_rss = 0;
                current_name = line.rsplit(' ').next().unwrap_or("").to_owned();
                continue;
            }
            if let Some(rest) = line.strip_prefix("Rss:")
                && let Some(value) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
            {
                current_rss = value;
                if current_name.is_empty() || current_name.starts_with('[') {
                    anon += value;
                } else if current_name.starts_with("/dev/shm") || current_name.contains("memfd") {
                    shmem += value;
                } else {
                    file += value;
                }
            }
        }
        if current_rss > 0 {
            vmas.push((current_rss, current_name));
        }
        vmas.sort_by_key(|&(kib, _)| std::cmp::Reverse(kib));
        vmas.truncate(8);
        (anon, file, shmem, vmas)
    }

    impl Sample {
        pub fn json(&self) -> String {
            let top: Vec<String> = self
                .top_vmas
                .iter()
                .map(|(kib, name)| format!("{kib}:{name}"))
                .collect();
            format!(
                "{{\"label\":\"{}\",\"rss_kib\":{},\"pss_kib\":{},\"uss_private_kib\":{},\"hwm_kib\":{},\"threads\":{},\"anon_rss_kib\":{},\"file_rss_kib\":{},\"shmem_rss_kib\":{},\"top_vmas_kib_name\":{:?}}}",
                self.label,
                self.rss_kib,
                self.pss_kib,
                self.private_kib,
                self.hwm_kib,
                self.threads,
                self.anon_rss_kib,
                self.file_rss_kib,
                self.shmem_rss_kib,
                top.join(","),
            )
        }
    }
}

struct Config {
    width: u32,
    height: u32,
    frames: usize,
    mode: String,
}

fn parse() -> Result<Config, String> {
    let mut config = Config {
        width: 1760,
        height: 1248,
        frames: 30,
        mode: "readback".into(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--width" => {
                config.width = args
                    .next()
                    .ok_or("--width needs value")?
                    .parse()
                    .map_err(|_| "bad width")?
            }
            "--height" => {
                config.height = args
                    .next()
                    .ok_or("--height needs value")?
                    .parse()
                    .map_err(|_| "bad height")?
            }
            "--frames" => {
                config.frames = args
                    .next()
                    .ok_or("--frames needs value")?
                    .parse()
                    .map_err(|_| "bad frames")?
            }
            "--mode" => config.mode = args.next().ok_or("--mode needs value")?,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if !matches!(
        config.mode.as_str(),
        "readback" | "perframe-alloc" | "no-readback"
    ) {
        return Err(format!("unknown mode: {}", config.mode));
    }
    Ok(config)
}

fn find_memory_type(
    instance: &Instance,
    physical: vk::PhysicalDevice,
    type_bits: u32,
    flags: vk::MemoryPropertyFlags,
) -> Option<u32> {
    let props = unsafe { instance.get_physical_device_memory_properties(physical) };
    (0..props.memory_type_count).find(|&i| {
        type_bits & (1 << i) != 0
            && props.memory_types[i as usize]
                .property_flags
                .contains(flags)
    })
}

fn main() {
    if let Err(error) = run() {
        eprintln!("driver_phase: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse()?;
    let vert_path = std::env::var("PHASE_VERT_SPV").map_err(|_| "PHASE_VERT_SPV not set")?;
    let frag_path = std::env::var("PHASE_FRAG_SPV").map_err(|_| "PHASE_FRAG_SPV not set")?;
    let vert_bytes = std::fs::read(&vert_path).map_err(|e| format!("read vert spv: {e}"))?;
    let frag_bytes = std::fs::read(&frag_path).map_err(|e| format!("read frag spv: {e}"))?;

    let mut stages: Vec<String> = Vec::new();
    let mut note = |label: &str, started: Instant| {
        let sample = mem_sample(label);
        stages.push(format!(
            "{{\"stage\":\"{}\",\"ms\":{:.3},\"mem_kib_rss_uss\":{},\"pss\":{},\"hwm\":{},\"threads\":{},\"anon\":{},\"file\":{},\"shmem\":{},\"top\":\"{}\"}}",
            label,
            started.elapsed().as_secs_f64() * 1e3,
            sample.rss_kib,
            sample.pss_kib,
            sample.hwm_kib,
            sample.threads,
            sample.anon_rss_kib,
            sample.file_rss_kib,
            sample.shmem_rss_kib,
            sample.top_vmas.iter().map(|(k, n)| format!("{k}:{n}")).collect::<Vec<_>>().join(","),
        ));
        println!(
            "{{\"stage\":\"{}\",\"ms\":{:.3}}}",
            label,
            started.elapsed().as_secs_f64() * 1e3,
        );
        println!("{}", sample.json());
    };

    let t = Instant::now();
    note("00-process-start", t);

    let t = Instant::now();
    // SAFETY: Entry::load loads the system loader; no preconditions.
    let entry = unsafe { Entry::load() }.map_err(|e| format!("Entry::load: {e}"))?;
    note("01-entry-load", t);

    let t = Instant::now();
    let app_name = CString::new("driver_phase").expect("static");
    let app = vk::ApplicationInfo::default()
        .application_name(&app_name)
        .api_version(vk::API_VERSION_1_3);
    let exts = [
        ash::khr::surface::NAME.as_ptr(),
        ash::khr::xcb_surface::NAME.as_ptr(),
        ash::khr::swapchain::NAME.as_ptr(),
    ];
    let instance_info = vk::InstanceCreateInfo::default()
        .application_info(&app)
        .enabled_extension_names(&exts[..2]);
    // SAFETY: app_name outlives create_instance call.
    let instance =
        unsafe { entry.create_instance(&instance_info, None) }.map_err(err("create_instance"))?;
    note("02-instance-create", t);

    let t = Instant::now();
    // SAFETY: instance is live.
    let physical = unsafe { instance.enumerate_physical_devices() }
        .map_err(err("enumerate"))?
        .into_iter()
        .next()
        .ok_or("no physical device")?;
    let queue_family = {
        // SAFETY: instance is live.
        let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
        families
            .iter()
            .position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or("no graphics queue")? as u32
    };
    note("03-enumerate-device", t);

    let t = Instant::now();
    // SAFETY: chains are writable and dropped after create_device returns.
    let mut f13 = vk::PhysicalDeviceVulkan13Features::default()
        .dynamic_rendering(true)
        .synchronization2(true)
        .shader_demote_to_helper_invocation(true);
    let mut f12 = vk::PhysicalDeviceVulkan12Features::default().host_query_reset(true);
    let priority = [1.0f32];
    let queues = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(queue_family)
        .queue_priorities(&priority)];
    let dev_exts = [ash::khr::swapchain::NAME.as_ptr()];
    let device_info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(&dev_exts)
        .push_next(&mut f13)
        .push_next(&mut f12);
    // SAFETY: physical/device_info valid for the call.
    let device: Device = unsafe { instance.create_device(physical, &device_info, None) }
        .map_err(err("create_device"))?;
    // SAFETY: queue family/index valid by construction above.
    let queue = unsafe { device.get_device_queue(queue_family, 0) };
    note("04-device-create", t);

    let t = Instant::now();
    // SAFETY: spv bytes are valid SPIR-V words from read files.
    let read_words = |bytes: &[u8]| -> Result<Vec<u32>, String> {
        if !bytes.len().is_multiple_of(4) {
            return Err("spv size not multiple of 4".into());
        }
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect())
    };
    let vert_words = read_words(&vert_bytes)?;
    let frag_words = read_words(&frag_bytes)?;
    let make_module = |words: &[u32]| -> Result<vk::ShaderModule, String> {
        // SAFETY: words outlive the call.
        unsafe {
            device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(words), None)
        }
        .map_err(err("shader module"))
    };
    let vert_mod = make_module(&vert_words)?;
    let frag_mod = make_module(&frag_words)?;
    let entry_name = CString::new("main").expect("static");
    let stages_info = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert_mod)
            .name(&entry_name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag_mod)
            .name(&entry_name),
    ];
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let blend_att = [vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(false)
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend_state = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_att);
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
    let layout = {
        // SAFETY: empty layout info.
        unsafe { device.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default(), None) }
            .map_err(err("pipeline layout"))?
    };
    let formats = [vk::Format::R8G8B8A8_UNORM];
    let mut rendering =
        vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
    let infos = [vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages_info)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport_state)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .color_blend_state(&blend_state)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering)];
    // SAFETY: all create infos reference live objects for the call.
    let pipelines =
        unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &infos, None) }
            .map_err(|(_, e)| format!("create_graphics_pipelines: {e:?}"))?;
    let pipeline = pipelines[0];
    // SAFETY: modules no longer needed after pipeline creation.
    unsafe {
        device.destroy_shader_module(vert_mod, None);
        device.destroy_shader_module(frag_mod, None);
    }
    note("05-pipelines-create", t);

    let t = Instant::now();
    let (image, image_mem) = {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .extent(vk::Extent3D {
                width: config.width,
                height: config.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        // SAFETY: info valid for call.
        let image = unsafe { device.create_image(&info, None) }.map_err(err("create_image"))?;
        // SAFETY: image live.
        let req = unsafe { device.get_image_memory_requirements(image) };
        let ty = find_memory_type(
            &instance,
            physical,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| {
            find_memory_type(
                &instance,
                physical,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE,
            )
        })
        .ok_or("no image memory type")?;
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(ty);
        // SAFETY: alloc valid.
        let mem = unsafe { device.allocate_memory(&alloc, None) }.map_err(err("allocate image"))?;
        // SAFETY: image/mem compatible by memory type selection.
        unsafe { device.bind_image_memory(image, mem, 0) }.map_err(err("bind image"))?;
        (image, mem)
    };
    let image_view = {
        let info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            );
        // SAFETY: info valid.
        unsafe { device.create_image_view(&info, None) }.map_err(err("image view"))?
    };
    note("06-image-create", t);

    let buf_size = u64::from(config.width) * u64::from(config.height) * 4;
    let make_buffer = |size: u64| -> Result<(vk::Buffer, vk::DeviceMemory, *mut u8), String> {
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_DST)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: info valid.
        let buffer = unsafe { device.create_buffer(&info, None) }.map_err(err("create_buffer"))?;
        // SAFETY: buffer live.
        let req = unsafe { device.get_buffer_memory_requirements(buffer) };
        // Prefer HOST_CACHED: on RADV the first HOST_VISIBLE|HOST_COHERENT
        // type is uncached and CPU readback runs ~100x slower (measured in
        // the RADV readback analysis); fall back to coherent-only.
        let ty = find_memory_type(
            &instance,
            physical,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE
                | vk::MemoryPropertyFlags::HOST_COHERENT
                | vk::MemoryPropertyFlags::HOST_CACHED,
        )
        .or_else(|| {
            find_memory_type(
                &instance,
                physical,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
        })
        .ok_or("no host buffer type")?;
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(ty);
        // SAFETY: alloc valid.
        let mem =
            unsafe { device.allocate_memory(&alloc, None) }.map_err(err("allocate buffer"))?;
        // SAFETY: map after bind below; bind first.
        unsafe { device.bind_buffer_memory(buffer, mem, 0) }.map_err(err("bind buffer"))?;
        // SAFETY: mem is HOST_VISIBLE and size covers the buffer.
        let ptr = unsafe { device.map_memory(mem, 0, size, vk::MemoryMapFlags::empty()) }
            .map_err(err("map buffer"))?;
        Ok((buffer, mem, ptr.cast::<u8>()))
    };
    let mut persistent: Option<(vk::Buffer, vk::DeviceMemory, *mut u8)> = None;
    if config.mode == "readback" {
        let t_buf = Instant::now();
        persistent = Some(make_buffer(buf_size)?);
        note("07-staging-buffer-create", t_buf);
    }

    // Command pool / buffer / fence / semaphore.
    let pool = {
        let info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        // SAFETY: info valid.
        unsafe { device.create_command_pool(&info, None) }.map_err(err("command pool"))?
    };
    // SAFETY: pool live.
    let cmds = unsafe {
        device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )
    }
    .map_err(err("allocate cmd"))?;
    let cmd = cmds[0];
    // SAFETY: empty create infos.
    let fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
        .map_err(err("fence"))?;

    let record = |cmd: vk::CommandBuffer, staging: Option<vk::Buffer>| -> Result<(), String> {
        // SAFETY: cmd belongs to this device and is reset by caller before record.
        unsafe { device.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default()) }
            .map_err(err("begin"))?;
        let barrier = vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::TOP_OF_PIPE)
            .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags2::empty())
            .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .image(image)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            );
        let dep =
            vk::DependencyInfo::default().image_memory_barriers(std::slice::from_ref(&barrier));
        // SAFETY: cmd recording, barrier references live image.
        unsafe { device.cmd_pipeline_barrier2(cmd, &dep) };
        let color_att = vk::RenderingAttachmentInfo::default()
            .image_view(image_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.1, 0.2, 0.3, 1.0],
                },
            });
        let rendering_info = vk::RenderingInfo::default()
            .render_area(vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D {
                    width: config.width,
                    height: config.height,
                },
            })
            .layer_count(1)
            .color_attachments(std::slice::from_ref(&color_att));
        // SAFETY: cmd recording.
        unsafe { device.cmd_begin_rendering(cmd, &rendering_info) };
        // SAFETY: cmd recording, pipeline/layout live.
        unsafe {
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            device.cmd_set_viewport(
                cmd,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: config.width as f32,
                    height: config.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            device.cmd_set_scissor(
                cmd,
                0,
                &[vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D {
                        width: config.width,
                        height: config.height,
                    },
                }],
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);
            device.cmd_end_rendering(cmd);
        }
        if let Some(staging) = staging {
            let barrier2 = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .image(image)
                .subresource_range(
                    vk::ImageSubresourceRange::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .level_count(1)
                        .layer_count(1),
                );
            let dep2 = vk::DependencyInfo::default()
                .image_memory_barriers(std::slice::from_ref(&barrier2));
            // SAFETY: cmd recording.
            unsafe { device.cmd_pipeline_barrier2(cmd, &dep2) };
            let region = vk::BufferImageCopy::default()
                .buffer_offset(0)
                .image_extent(vk::Extent3D {
                    width: config.width,
                    height: config.height,
                    depth: 1,
                })
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                );
            // SAFETY: cmd recording, staging buffer sized width*height*4.
            unsafe {
                device.cmd_copy_image_to_buffer(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    staging,
                    &[region],
                )
            };
        }
        // SAFETY: cmd recording.
        unsafe { device.end_command_buffer(cmd) }.map_err(err("end"))?;
        Ok(())
    };

    let mut submit_ms = Vec::new();
    let mut wait_ms = Vec::new();
    let mut copyout_ms = Vec::new();
    let mut checksum: u64 = 0;
    for frame in 0..config.frames {
        let mut transient: Option<(vk::Buffer, vk::DeviceMemory, *mut u8)> = None;
        let staging_buffer = match config.mode.as_str() {
            "no-readback" => None,
            "readback" => persistent.as_ref().map(|(b, _, _)| *b),
            "perframe-alloc" => {
                transient = Some(make_buffer(buf_size)?);
                transient.as_ref().map(|(b, _, _)| *b)
            }
            _ => unreachable!("mode validated in parse"),
        };
        // SAFETY: previous submit completed (fence waited each iteration).
        unsafe { device.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty()) }
            .map_err(err("reset cmd"))?;
        record(cmd, staging_buffer)?;
        // SAFETY: fence signalled from previous frame (or unsignalled initially after create? fences start unsignalled; reset requires... create signalled to allow first reset).
        // Fence was created unsignalled; reset_fences on unsignalled fence is valid.
        unsafe { device.reset_fences(&[fence]) }.map_err(err("reset fence"))?;
        let t_submit = Instant::now();
        let cmd_submit_info = vk::CommandBufferSubmitInfo::default().command_buffer(cmd);
        let cmd_submit_infos = [cmd_submit_info];
        let submit_info = vk::SubmitInfo2::default().command_buffer_infos(&cmd_submit_infos);
        let submit_infos = [submit_info];
        // SAFETY: cmd recording ended, fence valid.
        unsafe { device.queue_submit2(queue, &submit_infos, fence) }.map_err(err("submit"))?;
        submit_ms.push(t_submit.elapsed().as_secs_f64() * 1e3);
        let t_wait = Instant::now();
        // SAFETY: fence valid.
        unsafe { device.wait_for_fences(&[fence], true, u64::MAX) }.map_err(err("wait fence"))?;
        wait_ms.push(t_wait.elapsed().as_secs_f64() * 1e3);
        if let Some((_, _, ptr)) = transient.as_ref().or(persistent.as_ref()) {
            let t_copy = Instant::now();
            let bytes = buf_size as usize;
            // SAFETY: staging mapped for buf_size, fence guarantees copy complete.
            let slice = unsafe { std::slice::from_raw_parts(*ptr, bytes) };
            let copied: Vec<u8> = slice.to_vec();
            checksum = checksum.wrapping_add(
                copied
                    .iter()
                    .step_by(997)
                    .map(|&b| u64::from(b))
                    .sum::<u64>(),
            );
            copyout_ms.push(t_copy.elapsed().as_secs_f64() * 1e3);
        }
        if frame == 0 {
            note("08-first-frame-done", t_wait);
        }
        if let Some((buffer, mem, _ptr)) = transient {
            // SAFETY: ptr from map_memory of mem.
            unsafe {
                device.unmap_memory(mem);
                device.destroy_buffer(buffer, None);
                device.free_memory(mem, None);
            }
        }
    }
    let pct = |values: &[f64], p: usize| -> f64 {
        if values.is_empty() {
            return 0.0;
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        sorted[(sorted.len() * p)
            .div_ceil(100)
            .saturating_sub(1)
            .min(sorted.len() - 1)]
    };
    println!(
        "{{\"summary\":true,\"mode\":\"{}\",\"frames\":{},\"submit_p50_ms\":{:.3},\"wait_p50_ms\":{:.3},\"wait_p95_ms\":{:.3},\"copyout_first4k_p50_ms\":{:.3},\"checksum\":{},\"width\":{},\"height\":{}}}",
        config.mode,
        config.frames,
        pct(&submit_ms, 50),
        pct(&wait_ms, 50),
        pct(&wait_ms, 95),
        pct(&copyout_ms, 50),
        checksum,
        config.width,
        config.height,
    );
    let t = Instant::now();
    note("09-stable-end", t);

    // Teardown.
    // SAFETY: device idle before destroying objects used by submissions.
    unsafe { device.device_wait_idle() }.map_err(err("wait idle"))?;
    let t = Instant::now();
    if let Some((buffer, mem, _ptr)) = persistent.take() {
        // SAFETY: ownership of buffer/mem ends here.
        unsafe {
            device.unmap_memory(mem);
            device.destroy_buffer(buffer, None);
            device.free_memory(mem, None);
        }
    }
    // SAFETY: objects live until here.
    unsafe {
        device.destroy_fence(fence, None);
        device.free_command_buffers(pool, &[cmd]);
        device.destroy_command_pool(pool, None);
        device.destroy_image_view(image_view, None);
        device.destroy_image(image, None);
        device.free_memory(image_mem, None);
        device.destroy_pipeline(pipeline, None);
        device.destroy_pipeline_layout(layout, None);
        device.destroy_device(None);
        instance.destroy_instance(None);
    }
    note("10-after-destroy-all", t);
    Ok(())
}
