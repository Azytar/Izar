//! Vulkan 1.3 renderer for the terminal grid.
// Ash leaves handle lifetime and external synchronization to the caller; this owner retains
// created resources until device idle, and frame fences guard every mapped-buffer reuse.

use std::ffi::{CStr, CString};
use std::mem::size_of;
use std::ops::Range;
use std::ptr;

use ash::{Device, Entry, Instance, vk};
use bytemuck::{Pod, Zeroable};
use izar_config::{MAX_GRID_COLUMNS, MAX_GRID_ROWS, Palette};
use izar_core::{Cell, CellFlags, DEFAULT_COLOR, INDEXED_COLOR_TAG, RGB_COLOR_TAG, Terminal};
use izar_text::{CACHE_FULL, Font, GlyphInfo, GlyphUpload};

mod damage;

use damage::{DamageJournal, DamageRows, Update};

const FRAMES: usize = 2;
const ATLAS_SIZE: u32 = 1024;
const MAX_COLS: usize = MAX_GRID_COLUMNS;
const MAX_ROWS: usize = MAX_GRID_ROWS;
/// One full RGBA atlas plus headroom for 64 KiB of aligned incremental regions.
const UPLOAD_STAGING_SIZE: u64 = ATLAS_SIZE as u64 * ATLAS_SIZE as u64 * 4 + 4 * 65536;

// Glyph indices occupy at most 16 bits. A high-bit tag selects cell geometry
// in the shader without allocating atlas pixels or changing terminal content.
const GRAPHIC_TAG: u32 = 0x8000_0000;

fn graphic_cell(cell: Cell, grapheme: Option<&str>, palette: &Palette) -> Option<GpuCell> {
    if !matches!(cell.content, 0x2500..=0x259f | 0x2800..=0x28ff | 0x1fb00..=0x1fb3b)
        || grapheme.is_some_and(|text| text.chars().count() != 1)
    {
        return None;
    }
    Some(GpuCell {
        glyph: GRAPHIC_TAG | cell.content,
        fg: color(palette, cell.fg, true),
        bg: color(palette, cell.bg, false),
        flags: cell.flags,
        underline_color: u32::MAX,
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct GpuCell {
    pub glyph: u32,
    pub fg: u32,
    pub bg: u32,
    pub flags: u32,
    pub underline_color: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Pod, Zeroable)]
struct GpuGlyph {
    uv: [f32; 4],
    size_bearing: [f32; 4],
    bearing_advance: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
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

/// Maps a DECSCUSR cursor shape to the push-constant encoding.
fn push_cursor_style(style: izar_core::CursorStyle) -> u32 {
    match style {
        izar_core::CursorStyle::Block => 0,
        izar_core::CursorStyle::Underline => 1,
        izar_core::CursorStyle::Bar => 2,
    }
}

/// First and one-past-end cell rows of the underline decoration.
/// Mirrors the `thick` computation in the background shader.
#[cfg(test)]
fn underline_rows(cell_height: u32) -> (u32, u32) {
    let thick = (cell_height >> 4).max(1);
    (cell_height - thick, cell_height)
}

/// First and one-past-end cell rows of the strikethrough decoration.
/// Mirrors the background shader centering.
#[cfg(test)]
fn strikethrough_rows(cell_height: u32) -> (u32, u32) {
    let thick = (cell_height >> 4).max(1);
    let start = cell_height / 2 - thick / 2;
    (start, start + thick)
}

/// Pixel span of thin (bar/underline) cursors. Mirrors the background shader.
#[cfg(test)]
fn cursor_span(cell_extent: u32) -> u32 {
    2 * (cell_extent >> 4).max(1)
}

struct Buffer {
    handle: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
    size: vk::DeviceSize,
}

/// Expands a dirty glyph range to include `[start, end)` without dropping
/// earlier changes that have not reached the GPU yet.
/// Encodes a quad tightened to the opaque bounds of a monochrome glyph.
/// The padding lane holds `-(origin_x + origin_y*256 + width*65536 +
/// height*16777216)` so the shader can recover each field by division.
fn tight_metadata(metadata: GpuGlyph, info: GlyphInfo, atlas: &[u8]) -> GpuGlyph {
    if info.color || info.size[0] < 1.0 || info.size[1] < 1.0 {
        return metadata;
    }
    let x0 = (info.uv_min[0] * ATLAS_SIZE as f32) as u32;
    let y0 = (info.uv_min[1] * ATLAS_SIZE as f32) as u32;
    let width = info.size[0] as u32;
    let height = info.size[1] as u32;
    // The UV rectangle is derived from float metrics; clamp it to the atlas so
    // a glyph packed against the edge cannot index past the pixel buffer.
    let width = width.min(ATLAS_SIZE.saturating_sub(x0));
    let height = height.min(ATLAS_SIZE.saturating_sub(y0));
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0u32, 0u32);
    for y in 0..height {
        for x in 0..width {
            let value = atlas[((y0 + y) * ATLAS_SIZE + x0 + x) as usize];
            if value != 0 {
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return metadata;
    }
    let code = ((bottom - top) * 256 + (right - left)) as f32;
    let mut tightened = metadata;
    // The unused lanes carry the tight rectangle: x/y are the bitmap origin
    // (they duplicate the bearing) and z, the advance, is negated to mark the
    // quad. Lane 3 is the color-atlas selector and must keep its meaning.
    // Width and height share one lane as w + h*256, which stays exact in f32.
    tightened.bearing_advance[0] = left as f32;
    tightened.bearing_advance[1] = top as f32;
    tightened.bearing_advance[2] = -code;
    tightened
}

fn union_glyph_range(current: &mut Option<Range<usize>>, start: usize, end: usize) {
    match current {
        Some(range) => {
            range.start = range.start.min(start);
            range.end = range.end.max(end);
        }
        None => *current = Some(start..end),
    }
}

/// Reusable host-visible staging and command resources for atlas uploads.
struct AtlasUploader {
    staging: Buffer,
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    // A failed submit leaves the fence unsignaled with no work to retire it.
    // Waiting only while a submission is outstanding avoids a permanent hang.
    pending: bool,
}

struct Frame {
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    image_available: vk::Semaphore,
    fence: vk::Fence,
    cells: Buffer,
    glyphs: Buffer,
    descriptors: vk::DescriptorSet,
    dirty_rows: Vec<bool>,
    glyphs_dirty: Option<Range<usize>>,
}

struct SwapchainState {
    handle: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    views: Vec<vk::ImageView>,
    format: vk::Format,
    extent: vk::Extent2D,
    present_mode: vk::PresentModeKHR,
}

struct SurfaceContext<'a> {
    device: &'a Device,
    surface_loader: &'a ash::khr::surface::Instance,
    swapchain_loader: &'a ash::khr::swapchain::Device,
    physical: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
    queue_family: u32,
}

struct FrameSetup<'a> {
    instance: &'a Instance,
    device: &'a Device,
    physical: vk::PhysicalDevice,
    queue_family: u32,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    atlas_view: vk::ImageView,
    sampler: vk::Sampler,
    color_atlas_view: vk::ImageView,
    color_sampler: vk::Sampler,
}

struct AtlasUploadContext<'a> {
    instance: &'a Instance,
    device: &'a Device,
    physical: vk::PhysicalDevice,
    queue: vk::Queue,
    queue_family: u32,
    atlas: vk::Image,
}

/// One scissored repaint band: the pixel rectangle plus the instance range
/// (row-major, starting at `first_instance`) that fills it.
struct DamageBandRect {
    rect: vk::Rect2D,
    first_instance: u32,
    instances: u32,
}

struct FrameDraw<'a> {
    image: vk::Image,
    view: vk::ImageView,
    background: vk::Pipeline,
    text: vk::Pipeline,
    layout: vk::PipelineLayout,
    push: PushGrid,
    instances: u32,
    extent: vk::Extent2D,
    background_color: u32,
    draw_background: Option<BackgroundMode>,
    final_layout: vk::ImageLayout,
    readback: Option<vk::Buffer>,
    /// Timestamp pool and frame slot; None when profiling is disabled.
    timestamps: Option<(&'a GpuTimestamps, usize)>,
    /// Scissored update bands; None repaints the whole target. An empty
    /// band list preserves the target and draws nothing.
    damage: Option<Vec<DamageBandRect>>,
    /// Layout the target is already in, so a partial update preserves pixels.
    old_layout: vk::ImageLayout,
}

/// How frames are handed to the presentation engine.
///
/// Unsupported modes fall back to FIFO, which every surface must provide.
/// MAILBOX replaces a queued frame instead of blocking the submitter; IMMEDIATE
/// may tear and is never selected implicitly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentMode {
    #[default]
    Fifo,
    Mailbox,
    Immediate,
}

impl PresentMode {
    const fn vulkan(self) -> vk::PresentModeKHR {
        match self {
            Self::Fifo => vk::PresentModeKHR::FIFO,
            Self::Mailbox => vk::PresentModeKHR::MAILBOX,
            Self::Immediate => vk::PresentModeKHR::IMMEDIATE,
        }
    }
}

/// Optional host intervals. Missing stages were not reached by this call.
/// queue_present returning does not confirm on-screen presentation.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderTimings {
    pub prepare: Option<std::time::Duration>,
    pub fence_wait: Option<std::time::Duration>,
    pub acquire: Option<std::time::Duration>,
    pub upload: Option<std::time::Duration>,
    pub record_submit: Option<std::time::Duration>,
    pub present_call: Option<std::time::Duration>,
    pub surface_rebuild: Option<std::time::Duration>,
    /// No image was available without waiting, so nothing was drawn or
    /// presented. The caller must keep the damage pending and retry later
    /// instead of treating this as a completed frame.
    pub deferred: bool,
}

/// A zero-timeout Vulkan wait that has nothing to report yet.
///
/// `VK_TIMEOUT` (fence) and `VK_NOT_READY` (acquire) both mean "try again
/// later", never "fail": the reactor must stay free to drain X11 and the PTY.
fn would_block(result: vk::Result) -> bool {
    matches!(result, vk::Result::TIMEOUT | vk::Result::NOT_READY)
}

/// `vkResetQueryPool` is a host command and needs this Vulkan 1.2 feature.
fn host_query_reset_supported(instance: &Instance, physical: vk::PhysicalDevice) -> bool {
    let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
    let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut features12);
    // SAFETY: `features` chains a writable Vulkan12 features struct.
    unsafe { instance.get_physical_device_features2(physical, &mut features) };
    features12.host_query_reset == vk::TRUE
}

/// GPU timestamp spans for one submitted frame, in nanoseconds.
///
/// A missing span means its query results were not available when the frame
/// slot was recycled. Results are never waited for: a GPU interval is not CPU
/// time, and it may include bubbles where the shader units were idle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuFrameTimings {
    /// Whole command-buffer span, first to last timestamp.
    pub frame: Option<f64>,
    /// Dynamic-rendering span, including both draws.
    pub render: Option<f64>,
    /// Atlas transfer span; only the windowed renderer measures uploads.
    pub transfer: Option<f64>,
}

/// Query slots per frame: frame begin/end and render begin/end.
const TIMESTAMPS_PER_FRAME: u32 = 4;
/// Transfer begin/end live after every frame slot.
const TRANSFER_QUERY: u32 = TIMESTAMPS_PER_FRAME * FRAMES as u32;
const TIMESTAMP_QUERIES: u32 = TRANSFER_QUERY + 2;

/// Reusable timestamp query pool with deferred, non-blocking result reads.
///
/// Each frame-in-flight owns a fixed slot range. A slot is only reset after
/// its fence has retired, so a pending query is never overwritten.
struct GpuTimestamps {
    pool: vk::QueryPool,
    /// `timestampValidBits` mask: counters wrap inside this width.
    valid_mask: u64,
    /// Nanoseconds per tick (`timestampPeriod`).
    period_ns: f64,
    results: [GpuFrameTimings; FRAMES],
    /// A slot is readable only after a submission wrote it. Interior
    /// mutability keeps the recording path borrowing the pool immutably.
    submitted: [std::cell::Cell<bool>; FRAMES],
}

impl GpuTimestamps {
    fn new(
        instance: &Instance,
        device: &Device,
        physical: vk::PhysicalDevice,
        queue_family: u32,
    ) -> Result<Option<Self>, String> {
        let properties = unsafe { instance.get_physical_device_properties(physical) };
        if properties.limits.timestamp_compute_and_graphics == 0 {
            return Ok(None);
        }
        let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
        let valid_bits = families
            .get(queue_family as usize)
            .map_or(0, |family| family.timestamp_valid_bits);
        if valid_bits == 0 || !host_query_reset_supported(instance, physical) {
            return Ok(None);
        }
        let info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(TIMESTAMP_QUERIES);
        // SAFETY: the device is live and the pool description is valid.
        let pool = unsafe { device.create_query_pool(&info, None) }
            .map_err(vk_error("create timestamp query pool"))?;
        // SAFETY: the pool was just created and nothing references it yet.
        unsafe { device.reset_query_pool(pool, 0, TIMESTAMP_QUERIES) };
        Ok(Some(Self {
            pool,
            valid_mask: if valid_bits >= 64 {
                u64::MAX
            } else {
                (1u64 << valid_bits) - 1
            },
            period_ns: f64::from(properties.limits.timestamp_period),
            results: [GpuFrameTimings::default(); FRAMES],
            submitted: [const { std::cell::Cell::new(false) }; FRAMES],
        }))
    }

    fn destroy(&self, device: &Device) {
        // SAFETY: device idle has retired every query and the pool is owned here.
        unsafe { device.destroy_query_pool(self.pool, None) };
    }

    /// Resets a frame slot. The caller guarantees its fence signaled.
    fn reset(&self, device: &Device, frame: usize) {
        let base = frame as u32 * TIMESTAMPS_PER_FRAME;
        // SAFETY: no submission still references these queries.
        unsafe { device.reset_query_pool(self.pool, base, TIMESTAMPS_PER_FRAME) };
    }

    /// Resets the transfer pair after its upload fence signaled.
    fn reset_transfer(&self, device: &Device) {
        // SAFETY: the uploader fence serializes reuse of these two queries.
        unsafe { device.reset_query_pool(self.pool, TRANSFER_QUERY, 2) };
    }

    fn write(&self, device: &Device, command: vk::CommandBuffer, query: u32) {
        // SAFETY: `query` belongs to this pool and the command buffer is recording.
        unsafe {
            device.cmd_write_timestamp2(
                command,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                self.pool,
                query,
            )
        };
    }

    fn write_frame_begin(&self, device: &Device, command: vk::CommandBuffer, frame: usize) {
        self.submitted[frame].set(true);
        self.write(device, command, frame as u32 * TIMESTAMPS_PER_FRAME);
    }

    fn write_render_begin(&self, device: &Device, command: vk::CommandBuffer, frame: usize) {
        self.write(device, command, frame as u32 * TIMESTAMPS_PER_FRAME + 1);
    }

    fn write_render_end(&self, device: &Device, command: vk::CommandBuffer, frame: usize) {
        self.write(device, command, frame as u32 * TIMESTAMPS_PER_FRAME + 2);
    }

    fn write_frame_end(&self, device: &Device, command: vk::CommandBuffer, frame: usize) {
        self.write(device, command, frame as u32 * TIMESTAMPS_PER_FRAME + 3);
    }

    fn write_transfer_begin(&self, device: &Device, command: vk::CommandBuffer) {
        self.write(device, command, TRANSFER_QUERY);
    }

    fn write_transfer_end(&self, device: &Device, command: vk::CommandBuffer) {
        self.write(device, command, TRANSFER_QUERY + 1);
    }

    /// Reads four queries without waiting.
    ///
    /// `VK_NOT_READY` is the availability signal: without
    /// `VK_QUERY_RESULT_PARTIAL_BIT` the driver writes nothing until every
    /// query is ready, so a pending slot is simply deferred. Results are only
    /// read after the frame fence signals, so the ready case is the norm.
    fn read(
        &self,
        device: &Device,
        base: u32,
    ) -> Result<Option<[u64; TIMESTAMPS_PER_FRAME as usize]>, String> {
        let mut data = [0u64; TIMESTAMPS_PER_FRAME as usize];
        let flags = vk::QueryResultFlags::TYPE_64;
        // SAFETY: `data` holds one u64 per query and TYPE_64 requests 64-bit results.
        match unsafe { device.get_query_pool_results(self.pool, base, &mut data, flags) } {
            Ok(()) => {}
            Err(vk::Result::NOT_READY) => return Ok(None),
            Err(error) => return Err(format!("read timestamp queries: {error:?}")),
        }
        Ok(Some(data))
    }

    fn span(&self, start: u64, end: u64) -> f64 {
        (end.wrapping_sub(start) & self.valid_mask) as f64 * self.period_ns
    }

    /// Collects a retired frame slot and returns its spans when available.
    fn collect(
        &mut self,
        device: &Device,
        frame: usize,
    ) -> Result<Option<GpuFrameTimings>, String> {
        let base = frame as u32 * TIMESTAMPS_PER_FRAME;
        let Some([begin, render_begin, render_end, end]) = self.read(device, base)? else {
            return Ok(None);
        };
        let timings = GpuFrameTimings {
            frame: Some(self.span(begin, end)),
            render: Some(self.span(render_begin, render_end)),
            transfer: self.results[frame].transfer,
        };
        self.results[frame] = timings;
        Ok(Some(timings))
    }

    /// Collects the transfer pair after the upload fence signaled.
    fn collect_transfer(&mut self, device: &Device, frame: usize) -> Result<(), String> {
        let mut data = [0u64; 2];
        let flags = vk::QueryResultFlags::TYPE_64;
        // SAFETY: `data` holds one u64 per transfer query.
        match unsafe { device.get_query_pool_results(self.pool, TRANSFER_QUERY, &mut data, flags) }
        {
            Ok(()) => {}
            Err(vk::Result::NOT_READY) => return Ok(()),
            Err(error) => return Err(format!("read transfer timestamps: {error:?}")),
        }
        self.results[frame].transfer = Some(self.span(data[0], data[1]));
        Ok(())
    }
}

/// Owns the surface-bound Vulkan device and all frame-in-flight resources.
pub struct Renderer {
    _entry: Entry,
    instance: Instance,
    surface_loader: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical: vk::PhysicalDevice,
    device: Device,
    queue: vk::Queue,
    queue_family: u32,
    swapchain_loader: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    swapchain_images: Vec<vk::Image>,
    image_views: Vec<vk::ImageView>,
    present_ready: Vec<vk::Semaphore>,
    format: vk::Format,
    extent: vk::Extent2D,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    pipeline_layout: vk::PipelineLayout,
    background_pipeline: vk::Pipeline,
    text_pipeline: vk::Pipeline,
    atlas: vk::Image,
    atlas_memory: vk::DeviceMemory,
    atlas_view: vk::ImageView,
    atlas_sampler: vk::Sampler,
    color_atlas: vk::Image,
    color_atlas_memory: vk::DeviceMemory,
    color_atlas_view: vk::ImageView,
    color_atlas_sampler: vk::Sampler,
    frames: Vec<Frame>,
    frame_index: usize,
    uploader: AtlasUploader,
    gpu_cells: Vec<GpuCell>,
    background_coverage: BackgroundCoverage,
    gpu_glyphs: Vec<GpuGlyph>,
    atlas_initialized: bool,
    color_atlas_initialized: bool,
    uploaded_atlas: bool,
    uploaded_color_atlas: bool,
    pending_glyph_uploads: Vec<GlyphUpload>,
    glyphs_dirty: Option<Range<usize>>,
    grid_size: Option<(usize, usize)>,
    offset_x: i32,
    offset_y: i32,
    palette: Palette,
    cursor_color: Option<u32>,
    focused: bool,
    padding: [u32; 2],
    spacing: [i32; 2],
    present_mode: PresentMode,
    active_present: vk::PresentModeKHR,
    gpu: Option<GpuTimestamps>,
    gpu_profile: Option<GpuFrameTimings>,
    /// Per-swapchain-image content generations and damage (WSI path only).
    damage_journal: DamageJournal,
    /// Disjoint row bands changed by the last frame, consumed by the journal.
    pending_damage: Vec<DamageRows>,
    /// Harness switch read once at construction: when the environment asks
    /// for full repaints, the damage journal is bypassed.
    damage_disabled: bool,
    /// Visual damage since the last frame that rows cannot express (cursor
    /// style, blink phase, palette, spacing): the journal records an inexact
    /// generation for it, so no image presents unchanged across it.
    pending_non_row_damage: bool,
    /// Blink phase painted by the last recorded frame, when the cursor was
    /// visible then. A phase change repaints the cursor cell only.
    last_blink: Option<bool>,
}

/// Vulkan renderer for deterministic image readback without a window system.
pub struct OffscreenRenderer {
    tight_glyph_experiment: bool,
    _entry: Entry,
    instance: Instance,
    physical: vk::PhysicalDevice,
    device: Device,
    queue: vk::Queue,
    queue_family: u32,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    pipeline_layout: vk::PipelineLayout,
    background_pipeline: vk::Pipeline,
    text_pipeline: vk::Pipeline,
    atlas: vk::Image,
    atlas_memory: vk::DeviceMemory,
    atlas_view: vk::ImageView,
    atlas_sampler: vk::Sampler,
    color_atlas: vk::Image,
    color_atlas_memory: vk::DeviceMemory,
    color_atlas_view: vk::ImageView,
    color_atlas_sampler: vk::Sampler,
    target: vk::Image,
    target_memory: vk::DeviceMemory,
    target_view: vk::ImageView,
    extent: vk::Extent2D,
    frames: Vec<Frame>,
    atlas_initialized: bool,
    color_atlas_initialized: bool,
    atlas_uploaded: bool,
    color_uploaded: bool,
    show_cursor: bool,
    offset_x: i32,
    offset_y: i32,
    palette: Palette,
    cursor_color: Option<u32>,
    focused: bool,
    padding: [u32; 2],
    spacing: [i32; 2],
    gpu: Option<GpuTimestamps>,
    gpu_profile: Option<GpuFrameTimings>,
    damage: Option<vk::Rect2D>,
    target_valid: bool,
    /// Experimental flat-attribute dense background pipeline (QUASAR Q4).
    /// None unless enabled; production rendering never selects it.
    dense_experiment_enabled: bool,
    dense_experiment_force: bool,
}

impl OffscreenRenderer {
    /// Creates Vulkan 1.3 graphics resources without requesting any surface extensions.
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("offscreen target dimensions must be nonzero".into());
        }
        let entry = unsafe { Entry::load() }.map_err(|error| format!("Vulkan loader: {error}"))?;
        let app_name = CString::new("izar-offscreen").expect("static string has no nul");
        let app = vk::ApplicationInfo::default()
            .application_name(&app_name)
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_3);
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app),
                None,
            )
        }
        .map_err(vk_error("offscreen Vulkan instance creation"))?;
        let (physical, queue_family) = choose_offscreen_device(&instance)?;
        let priority = [1.0f32];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priority)];
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true)
            .shader_demote_to_helper_invocation(true);
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        if host_query_reset_supported(&instance, physical) {
            features12 = features12.host_query_reset(true);
        }
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .push_next(&mut features13)
            .push_next(&mut features12);
        let device = unsafe { instance.create_device(physical, &device_info, None) }
            .map_err(vk_error("offscreen Vulkan logical device creation"))?;
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let descriptor_layout = create_descriptor_layout(&device)?;
        let push_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushGrid>() as u32)];
        let pipeline_layout = unsafe {
            device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&[descriptor_layout])
                    .push_constant_ranges(&push_range),
                None,
            )
        }
        .map_err(vk_error("offscreen pipeline layout"))?;
        let format = vk::Format::R8G8B8A8_UNORM;
        let background_pipeline = create_pipeline(
            &device,
            pipeline_layout,
            format,
            include_bytes!(concat!(env!("OUT_DIR"), "/background.vert.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/background.frag.spv")),
            false,
        )?;
        let text_pipeline = create_pipeline(
            &device,
            pipeline_layout,
            format,
            include_bytes!(concat!(env!("OUT_DIR"), "/text.vert.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/text.frag.spv")),
            true,
        )?;
        let (atlas, atlas_memory, atlas_view, atlas_sampler) =
            create_atlas(&instance, &device, physical, vk::Format::R8_UNORM)?;
        let (color_atlas, color_atlas_memory, color_atlas_view, color_atlas_sampler) =
            create_atlas(&instance, &device, physical, vk::Format::R8G8B8A8_UNORM)?;
        let (target, target_memory, target_view) =
            create_offscreen_target(&instance, &device, physical, width, height)?;
        let descriptor_pool = create_descriptor_pool(&device)?;
        let frames = create_frames(FrameSetup {
            instance: &instance,
            device: &device,
            physical,
            queue_family,
            pool: descriptor_pool,
            layout: descriptor_layout,
            atlas_view,
            sampler: atlas_sampler,
            color_atlas_view,
            color_sampler: color_atlas_sampler,
        })?;
        Ok(Self {
            tight_glyph_experiment: false,
            _entry: entry,
            instance,
            physical,
            device,
            queue,
            queue_family,
            descriptor_layout,
            descriptor_pool,
            pipeline_layout,
            background_pipeline,
            text_pipeline,
            atlas,
            atlas_memory,
            atlas_view,
            atlas_sampler,
            color_atlas,
            color_atlas_memory,
            color_atlas_view,
            color_atlas_sampler,
            target,
            target_memory,
            target_view,
            extent: vk::Extent2D { width, height },
            frames,
            atlas_initialized: false,
            color_atlas_initialized: false,
            atlas_uploaded: false,
            color_uploaded: false,
            show_cursor: false,
            offset_x: 0,
            offset_y: 0,
            palette: Palette::DARK,
            cursor_color: None,
            focused: true,
            padding: [0; 2],
            spacing: [0; 2],
            gpu: None,
            gpu_profile: None,
            damage: None,
            target_valid: false,
            dense_experiment_enabled: false,
            dense_experiment_force: false,
        })
    }

    /// Selects the experimental dense background path.
    ///
    /// This is a QUASAR measurement facility, not a production setting: the
    /// production renderer already selects between sparse and dense shading.
    /// With `force_dense` the dense shading is also used below the production
    /// coverage threshold, which is how the sparse/dense crossover is
    /// measured for both strategies.
    /// PULSAR experiment: encode a glyph quad tightened to its opaque bounds
    /// in the atlas metadata's padding lane (negative code). Not reachable
    /// from the application.
    pub fn set_tight_glyph_experiment(&mut self, enabled: bool) {
        self.tight_glyph_experiment = enabled;
    }

    pub fn set_dense_background_experiment(
        &mut self,
        enabled: bool,
        force_dense: bool,
    ) -> Result<(), String> {
        self.dense_experiment_enabled = enabled;
        self.dense_experiment_force = force_dense;
        Ok(())
    }

    /// Restricts the next render to a pixel rectangle.
    ///
    /// The target keeps its previous contents outside the rectangle, so this
    /// models a persistent render target updated by damage. `None` repaints
    /// everything. Clamped to the target extent.
    pub fn set_damage(&mut self, rect: Option<(u32, u32, u32, u32)>) {
        self.damage = rect.map(|(x, y, width, height)| {
            let x = x.min(self.extent.width);
            let y = y.min(self.extent.height);
            vk::Rect2D {
                offset: vk::Offset2D {
                    x: x as i32,
                    y: y as i32,
                },
                extent: vk::Extent2D {
                    width: width.min(self.extent.width - x),
                    height: height.min(self.extent.height - y),
                },
            }
        });
    }

    /// Enables GPU timestamp collection for this renderer.
    ///
    /// Returns an error when the device or queue family exposes no timestamp
    /// support, rather than silently reporting zero-cost spans.
    pub fn enable_gpu_profiling(&mut self) -> Result<(), String> {
        if self.gpu.is_none() {
            self.gpu = GpuTimestamps::new(
                &self.instance,
                &self.device,
                self.physical,
                self.queue_family,
            )?;
        }
        if self.gpu.is_none() {
            return Err("device does not support timestamp queries".into());
        }
        Ok(())
    }

    /// The most recent GPU spans, when profiling is enabled and available.
    pub const fn gpu_profile(&self) -> Option<GpuFrameTimings> {
        self.gpu_profile
    }

    /// Enables the terminal cursor in snapshots; snapshots hide it by default.
    pub const fn set_show_cursor(&mut self, show: bool) {
        self.show_cursor = show;
    }

    /// Installs a colour palette. Takes effect on the next frame; nothing is
    /// re-rasterized because glyph masks do not depend on colour.
    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }

    /// Overrides the cursor paint; None derives it from the cell foreground.
    pub fn set_cursor_color(&mut self, color: Option<u32>) {
        self.cursor_color = color.map(pack_rgb);
    }

    /// Unfocused windows show a steady hollow cursor instead of a filled cell.
    pub const fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// The palette in use, so callers can report or round-trip it.
    pub const fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Insets the cell grid without scaling glyph pixels or cell backgrounds.
    pub const fn set_padding(&mut self, x: u32, y: u32) {
        self.padding = [x, y];
    }

    /// Adjusts cell strides; font bearings and raster size stay unchanged.
    pub const fn set_cell_spacing(&mut self, letters: i32, lines: i32) {
        self.spacing = [letters, lines];
    }

    /// Sets the glyph offset without changing cell geometry.
    pub const fn set_glyph_offset(&mut self, x: i32, y: i32) {
        self.offset_x = x;
        self.offset_y = y;
    }

    /// Marks the atlas as needing a full re-upload on the next render call.
    pub fn invalidate_atlas(&mut self) {
        self.atlas_uploaded = false;
        self.color_uploaded = false;
    }

    /// Renders the current viewport and returns tightly packed RGBA8 pixels.
    pub fn render(&mut self, terminal: &mut Terminal, font: &mut Font) -> Result<Vec<u8>, String> {
        let grid = terminal.active_grid();
        let (cols, rows) = (grid.width(), grid.height());
        let metrics = font.metrics();
        let count = cols
            .checked_mul(rows)
            .ok_or("terminal grid size overflow")?;
        let mut cells = vec![GpuCell::zeroed(); count];
        let mut glyphs = Vec::new();
        let mut uploads = Vec::new();
        for replacement in [false, true] {
            glyphs.clear();
            glyphs.push(GpuGlyph::zeroed());
            uploads.clear();
            let result: Result<(), String> = (|| {
                if let Some(upload) = font.glyph('\u{fffd}', false, false)?.2 {
                    uploads.push(upload);
                }
                let mut pre_context = String::new();
                let mut post_context = String::new();
                for row in 0..rows {
                    for column in 0..cols {
                        let cell = terminal.viewport_cell(row, column).unwrap_or(Cell::EMPTY);
                        if cell.content == 0 || cell.flags().contains(CellFlags::WIDE_SPACER) {
                            cells[row * cols + column] = GpuCell {
                                glyph: u32::MAX,
                                fg: color(&self.palette, cell.fg, true),
                                bg: color(&self.palette, cell.bg, false),
                                flags: cell.flags,
                                underline_color: u32::MAX,
                            };
                            continue;
                        }
                        if let Some(graphic) = graphic_cell(
                            cell,
                            terminal.viewport_stored_grapheme(row, column),
                            &self.palette,
                        ) {
                            cells[row * cols + column] = graphic;
                            continue;
                        }
                        let ch = char::from_u32(cell.content).unwrap_or('\u{fffd}');
                        let context = if Font::requires_contextual_shaping(ch) {
                            terminal.fill_viewport_shaping_context(
                                row,
                                column,
                                &mut pre_context,
                                &mut post_context,
                            );
                            Some((pre_context.as_str(), post_context.as_str()))
                        } else {
                            None
                        };
                        let bold = cell.flags().contains(CellFlags::BOLD);
                        let italic = cell.flags().contains(CellFlags::ITALIC);
                        let (glyph, info, upload) = rasterize_cell(
                            font,
                            ch,
                            terminal.viewport_stored_grapheme(row, column),
                            context,
                            bold,
                            italic,
                            replacement,
                        )?;
                        if let Some(upload) = upload {
                            uploads.push(upload);
                        }
                        let metadata = GpuGlyph {
                            uv: [
                                info.uv_min[0],
                                info.uv_min[1],
                                info.uv_max[0],
                                info.uv_max[1],
                            ],
                            size_bearing: [
                                info.size[0],
                                info.size[1],
                                info.bearing[0],
                                info.bearing[1],
                            ],
                            // The padding lane carries the color-atlas selector the
                            // text shader reads; the std430 layout is unchanged.
                            bearing_advance: [
                                info.bearing[0],
                                info.bearing[1],
                                info.advance,
                                u32::from(info.color) as f32,
                            ],
                        };
                        // Grow the glyph table without truncating entries that earlier
                        // cells in this frame already recorded; `resize` would shrink it
                        // when a cache hit references a smaller index than the maximum.
                        if glyphs.len() <= glyph as usize {
                            glyphs.resize(glyph as usize + 1, GpuGlyph::zeroed());
                        }
                        let metadata = if self.tight_glyph_experiment {
                            tight_metadata(metadata, info, font.atlas_pixels())
                        } else {
                            metadata
                        };
                        glyphs[glyph as usize] = metadata;
                        cells[row * cols + column] = GpuCell {
                            glyph,
                            fg: color(&self.palette, cell.fg, true),
                            bg: color(&self.palette, cell.bg, false),
                            flags: cell.flags,
                            underline_color: u32::MAX,
                        };
                    }
                }
                Ok(())
            })();
            match result {
                Err(error) if error == CACHE_FULL && !replacement => {
                    font.invalidate_atlas();
                    self.invalidate_atlas();
                }
                other => {
                    other?;
                    break;
                }
            }
        }

        for row in 0..rows {
            for column in 0..cols {
                cells[row * cols + column].underline_color = terminal
                    .viewport_underline_color(row, column)
                    .map_or(u32::MAX, |value| color(&self.palette, value, true));
            }
        }
        let frame = &mut self.frames[0];
        unsafe { self.device.wait_for_fences(&[frame.fence], true, u64::MAX) }
            .map_err(vk_error("wait for offscreen frame"))?;
        let cell_bytes = bytemuck::cast_slice(&cells);
        let glyph_bytes = bytemuck::cast_slice(&glyphs);
        if cell_bytes.len() as u64 > frame.cells.size
            || glyph_bytes.len() as u64 > frame.glyphs.size
        {
            return Err("offscreen terminal data exceeds SSBO capacity".into());
        }
        unsafe {
            ptr::copy_nonoverlapping(cell_bytes.as_ptr(), frame.cells.mapped, cell_bytes.len());
            ptr::copy_nonoverlapping(glyph_bytes.as_ptr(), frame.glyphs.mapped, glyph_bytes.len());
        }
        if !self.atlas_uploaded {
            upload_offscreen_atlas(
                AtlasUploadContext {
                    instance: &self.instance,
                    device: &self.device,
                    physical: self.physical,
                    queue: self.queue,
                    queue_family: self.queue_family,
                    atlas: self.atlas,
                },
                font.atlas_pixels(),
                false,
                self.atlas_initialized,
            )?;
            self.atlas_initialized = true;
            upload_offscreen_atlas(
                AtlasUploadContext {
                    instance: &self.instance,
                    device: &self.device,
                    physical: self.physical,
                    queue: self.queue,
                    queue_family: self.queue_family,
                    atlas: self.color_atlas,
                },
                font.color_atlas_pixels(),
                true,
                self.color_atlas_initialized,
            )?;
            self.color_atlas_initialized = true;
            self.atlas_uploaded = true;
            self.color_uploaded = true;
        } else if !uploads.is_empty() {
            // Monochrome and color uploads target different atlas images.
            let (color_uploads, mask_uploads): (Vec<GlyphUpload>, Vec<GlyphUpload>) =
                uploads.into_iter().partition(|upload| upload.color);
            if !mask_uploads.is_empty() {
                upload_atlas_regions(
                    AtlasUploadContext {
                        instance: &self.instance,
                        device: &self.device,
                        physical: self.physical,
                        queue: self.queue,
                        queue_family: self.queue_family,
                        atlas: self.atlas,
                    },
                    &mask_uploads,
                    true,
                )?;
            }
            if !color_uploads.is_empty() {
                upload_atlas_regions(
                    AtlasUploadContext {
                        instance: &self.instance,
                        device: &self.device,
                        physical: self.physical,
                        queue: self.queue,
                        queue_family: self.queue_family,
                        atlas: self.color_atlas,
                    },
                    &color_uploads,
                    self.color_uploaded,
                )?;
                self.color_uploaded = true;
            }
        }
        let readback = create_buffer(
            &self.instance,
            &self.device,
            self.physical,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            u64::from(self.extent.width) * u64::from(self.extent.height) * 4,
            vk::BufferUsageFlags::TRANSFER_DST,
        )?;
        let selection_color = pack_rgb(self.palette.selection);
        let selection = terminal.selection_cell_range();
        let background_color = pack_rgb(self.palette.background);
        let mut push = PushGrid {
            cols: cols as u32,
            rows: rows as u32,
            cell_width: metrics.width.saturating_add_signed(self.spacing[0]).max(1) as f32,
            cell_height: metrics.height.saturating_add_signed(self.spacing[1]).max(1) as f32,
            ascent: metrics.ascent as f32,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            cursor: (terminal.cursor().row * cols + terminal.cursor().column) as u32,
            cursor_visible: u32::from(self.show_cursor && terminal.modes().cursor_visible),
            // The offscreen target must mirror the swapchain path, otherwise
            // selection behaviour would be untested rather than passed.
            selection_start: selection.map_or(u32::MAX, |range| range.0),
            selection_end: selection.map_or(u32::MAX, |range| range.1),
            cursor_style: if self.focused {
                push_cursor_style(terminal.modes().cursor_style)
            } else {
                3
            },
            selection_color,
            padding_x: self.padding[0],
            padding_y: self.padding[1],
            cursor_color: self.cursor_color.unwrap_or(u32::MAX),
            background_color,
            background_dense: 0,
        };
        let draw_background = background_mode(&cells, &push, background_color);
        push.background_dense = u32::from(draw_background == Some(BackgroundMode::Dense));
        let experimental_dense = self.dense_experiment_enabled
            && (draw_background.is_some() || self.dense_experiment_force);
        if experimental_dense {
            push.background_dense = 1;
        }
        // Forcing dense shading means drawing backgrounds even when the
        // heuristic would have skipped them entirely.
        let draw_background = if experimental_dense && draw_background.is_none() {
            Some(BackgroundMode::Dense)
        } else {
            draw_background
        };
        // A partial update must load the previous contents; the first frame
        // has nothing valid to preserve and always clears.
        let damage = self
            .target_valid
            .then_some(self.damage)
            .flatten()
            .map(|rect| {
                vec![DamageBandRect {
                    rect,
                    first_instance: 0,
                    instances: count as u32,
                }]
            });
        let old_layout = if damage.is_some() {
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL
        } else {
            vk::ImageLayout::UNDEFINED
        };
        record_frame(
            &self.device,
            frame,
            &FrameDraw {
                image: self.target,
                view: self.target_view,
                background: self.background_pipeline,
                text: self.text_pipeline,
                layout: self.pipeline_layout,
                push,
                instances: count as u32,
                extent: self.extent,
                background_color,
                draw_background,
                final_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                readback: Some(readback.handle),
                timestamps: self.gpu.as_ref().map(|gpu| (gpu, 0)),
                damage,
                old_layout,
            },
        )?;
        unsafe { self.device.reset_fences(&[frame.fence]) }
            .map_err(vk_error("reset offscreen frame fence"))?;
        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.command)];
        let submit = [vk::SubmitInfo2::default().command_buffer_infos(&commands)];
        unsafe { self.device.queue_submit2(self.queue, &submit, frame.fence) }
            .map_err(vk_error("submit offscreen frame"))?;
        unsafe { self.device.wait_for_fences(&[frame.fence], true, u64::MAX) }
            .map_err(vk_error("wait for offscreen readback"))?;
        if let Some(gpu) = &mut self.gpu {
            let profile = gpu.collect(&self.device, 0)?;
            self.gpu_profile = profile;
        }
        let byte_count = (self.extent.width * self.extent.height * 4) as usize;
        let pixels = unsafe { std::slice::from_raw_parts(readback.mapped, byte_count) }.to_vec();
        destroy_buffer(&self.device, &readback);
        self.target_valid = true;
        Ok(pixels)
    }
}

fn surface_cursor_visible(terminal: &Terminal, focused: bool, blink_on: bool) -> bool {
    let modes = terminal.modes();
    modes.cursor_visible
        && terminal.viewport_offset() == 0
        && (!focused || !modes.cursor_blink || blink_on)
}

impl Renderer {
    /// Creates the XCB surface and a Vulkan 1.3 swapchain for an existing X11 window.
    pub fn new(
        connection: *mut std::ffi::c_void,
        window: u32,
        width: u32,
        height: u32,
        present_mode: PresentMode,
    ) -> Result<Self, String> {
        // Entry owns the dynamically loaded Vulkan loader for the entire instance lifetime.
        let entry = unsafe { Entry::load() }.map_err(|error| format!("Vulkan loader: {error}"))?;
        let app_name = CString::new("izar").expect("static string has no nul");
        let app = vk::ApplicationInfo::default()
            .application_name(&app_name)
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .engine_name(&app_name)
            .engine_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_3);
        let extensions = [
            ash::khr::surface::NAME.as_ptr(),
            ash::khr::xcb_surface::NAME.as_ptr(),
        ];
        let instance_info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&extensions);
        // Instance extension names are static NUL-terminated Vulkan constants.
        let instance = unsafe { entry.create_instance(&instance_info, None) }
            .map_err(vk_error("Vulkan instance creation"))?;
        let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);
        let xcb_loader = ash::khr::xcb_surface::Instance::new(&entry, &instance);
        let surface_info = vk::XcbSurfaceCreateInfoKHR::default()
            .connection(connection.cast())
            .window(window);
        // The XCB connection and window stay alive in app for longer than Renderer.
        let surface = unsafe { xcb_loader.create_xcb_surface(&surface_info, None) }
            .map_err(vk_error("XCB surface creation"))?;
        let (physical, queue_family) = choose_device(&instance, &surface_loader, surface)?;
        let priority = [1.0f32];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priority)];
        let device_extensions = [ash::khr::swapchain::NAME.as_ptr()];
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true)
            .shader_demote_to_helper_invocation(true);
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        if host_query_reset_supported(&instance, physical) {
            features12 = features12.host_query_reset(true);
        }
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&device_extensions)
            .push_next(&mut features13)
            .push_next(&mut features12);
        let device = unsafe { instance.create_device(physical, &device_info, None) }
            .map_err(vk_error("Vulkan logical device creation"))?;
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
        let swapchain_loader = ash::khr::swapchain::Device::new(&instance, &device);
        let surface_context = SurfaceContext {
            device: &device,
            surface_loader: &surface_loader,
            swapchain_loader: &swapchain_loader,
            physical,
            surface,
            queue_family,
        };
        let params = surface_parameters(&surface_context, width, height, present_mode)?;
        let swap = create_swapchain(&surface_context, &params)?;
        let swap_image_count = swap.images.len();
        let descriptor_layout = create_descriptor_layout(&device)?;
        let push_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushGrid>() as u32)];
        let set_layouts = [descriptor_layout];
        let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_range);
        let pipeline_layout = unsafe { device.create_pipeline_layout(&pipeline_layout_info, None) }
            .map_err(vk_error("Vulkan pipeline layout"))?;
        let background_pipeline = create_pipeline(
            &device,
            pipeline_layout,
            swap.format,
            include_bytes!(concat!(env!("OUT_DIR"), "/background.vert.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/background.frag.spv")),
            false,
        )?;
        let text_pipeline = create_pipeline(
            &device,
            pipeline_layout,
            swap.format,
            include_bytes!(concat!(env!("OUT_DIR"), "/text.vert.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/text.frag.spv")),
            true,
        )?;
        let (atlas, atlas_memory, atlas_view, atlas_sampler) =
            create_atlas(&instance, &device, physical, vk::Format::R8_UNORM)?;
        let (color_atlas, color_atlas_memory, color_atlas_view, color_atlas_sampler) =
            create_atlas(&instance, &device, physical, vk::Format::R8G8B8A8_UNORM)?;
        let descriptor_pool = create_descriptor_pool(&device)?;
        let frames = create_frames(FrameSetup {
            instance: &instance,
            device: &device,
            physical,
            queue_family,
            pool: descriptor_pool,
            layout: descriptor_layout,
            atlas_view,
            sampler: atlas_sampler,
            color_atlas_view,
            color_sampler: color_atlas_sampler,
        })?;
        let present_ready = create_present_semaphores(&device, swap.images.len())?;
        let uploader = create_atlas_uploader(&instance, &device, physical, queue_family)?;
        Ok(Self {
            _entry: entry,
            instance,
            surface_loader,
            surface,
            physical,
            device,
            queue,
            queue_family,
            swapchain_loader,
            swapchain: swap.handle,
            swapchain_images: swap.images,
            image_views: swap.views,
            present_ready,
            format: swap.format,
            extent: swap.extent,
            descriptor_layout,
            descriptor_pool,
            pipeline_layout,
            background_pipeline,
            text_pipeline,
            atlas,
            atlas_memory,
            atlas_view,
            atlas_sampler,
            color_atlas,
            color_atlas_memory,
            color_atlas_view,
            color_atlas_sampler,
            frames,
            frame_index: 0,
            uploader,
            gpu_cells: Vec::new(),
            background_coverage: BackgroundCoverage::default(),
            gpu_glyphs: vec![GpuGlyph::zeroed()],
            atlas_initialized: false,
            color_atlas_initialized: false,
            uploaded_atlas: false,
            uploaded_color_atlas: false,
            pending_glyph_uploads: Vec::new(),
            glyphs_dirty: None,
            grid_size: None,
            offset_x: 0,
            offset_y: 0,
            palette: Palette::DARK,
            cursor_color: None,
            focused: true,
            padding: [0; 2],
            spacing: [0; 2],
            present_mode,
            active_present: swap.present_mode,
            gpu: None,
            gpu_profile: None,
            damage_journal: {
                let mut journal = DamageJournal::default();
                journal.reset(swap_image_count);
                journal
            },
            pending_damage: Vec::new(),
            damage_disabled: damage_disabled_from_env(),
            pending_non_row_damage: false,
            last_blink: None,
        })
    }

    /// Enables GPU timestamp collection for this renderer.
    ///
    /// Disabled by default: the queries are opt-in so the production frame
    /// path pays nothing when profiling is off.
    pub fn enable_gpu_profiling(&mut self) -> Result<(), String> {
        if self.gpu.is_none() {
            self.gpu = GpuTimestamps::new(
                &self.instance,
                &self.device,
                self.physical,
                self.queue_family,
            )?;
        }
        if self.gpu.is_none() {
            return Err("device does not support timestamp queries".into());
        }
        Ok(())
    }

    /// The latest GPU spans, collected only after the frame fence retired.
    pub const fn gpu_profile(&self) -> Option<GpuFrameTimings> {
        self.gpu_profile
    }

    /// Installs a colour palette. Takes effect on the next frame; nothing is
    /// re-rasterized because glyph masks do not depend on colour.
    pub fn set_palette(&mut self, palette: Palette) {
        if self.palette != palette {
            self.grid_size = None;
            self.pending_non_row_damage = true;
        }
        self.palette = palette;
    }

    /// Overrides the cursor paint; None derives it from the cell foreground.
    pub fn set_cursor_color(&mut self, color: Option<u32>) {
        let packed = color.map(pack_rgb);
        if self.cursor_color != packed {
            self.pending_non_row_damage = true;
        }
        self.cursor_color = packed;
    }

    /// Unfocused windows show a steady hollow cursor instead of a filled cell.
    pub fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.pending_non_row_damage = true;
        }
        self.focused = focused;
    }

    /// Whether this blink phase paints the cursor on the window surface.
    pub fn cursor_visible(&self, terminal: &Terminal, blink_on: bool) -> bool {
        surface_cursor_visible(terminal, self.focused, blink_on)
    }

    /// The palette in use, so callers can report or round-trip it.
    pub const fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Uploads changed grid rows and presents one frame.
    pub fn render(
        &mut self,
        terminal: &mut Terminal,
        font: &mut Font,
        cursor_blink_on: bool,
    ) -> Result<(), String> {
        self.render_with_timings(terminal, font, cursor_blink_on, false)
            .map(|_| ())
    }

    /// Measures only when requested, without adding GPU synchronization.
    pub fn render_with_timings(
        &mut self,
        terminal: &mut Terminal,
        font: &mut Font,
        cursor_blink_on: bool,
        measure: bool,
    ) -> Result<RenderTimings, String> {
        let mut timings = RenderTimings::default();
        let started = measure.then(std::time::Instant::now);
        let (width, height) = {
            let grid = terminal.active_grid();
            (grid.width(), grid.height())
        };
        let count = width * height;
        if width > MAX_COLS || height > MAX_ROWS {
            return Err(format!(
                "terminal grid exceeds per-frame SSBO capacity ({MAX_COLS}x{MAX_ROWS})"
            ));
        }
        self.prepare_grid(terminal, font, width, height, count)?;
        timings.prepare = started.map(|start| start.elapsed());
        let started = measure.then(std::time::Instant::now);
        let frame_index = self.frame_index;
        let fence = self.frames[frame_index].fence;
        let image_available = self.frames[frame_index].image_available;
        // A zero timeout keeps the reactor responsive: if the previous frame
        // has not retired, report "retry" instead of sleeping in the event loop.
        match unsafe { self.device.wait_for_fences(&[fence], true, 0) } {
            Ok(()) => {}
            Err(result) if would_block(result) => {
                timings.deferred = true;
                return Ok(timings);
            }
            Err(result) => return Err(vk_error("wait frame fence")(result)),
        }
        timings.fence_wait = started.map(|start| start.elapsed());
        if let Some(gpu) = &mut self.gpu {
            let profile = gpu.collect(&self.device, frame_index)?;
            if profile.is_some() {
                self.gpu_profile = profile;
            }
        }
        let started = measure.then(std::time::Instant::now);
        let acquired = unsafe {
            self.swapchain_loader.acquire_next_image(
                self.swapchain,
                0,
                image_available,
                vk::Fence::null(),
            )
        };
        timings.acquire = started.map(|start| start.elapsed());
        let (image_index, suboptimal) = match acquired {
            Ok(result) => result,
            // The presentation engine owns every image right now. Returning
            // lets the reactor service input/PTY; the pacer retries shortly.
            Err(result) if would_block(result) => {
                timings.deferred = true;
                return Ok(timings);
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                let started = measure.then(std::time::Instant::now);
                let rebuilt =
                    self.recreate_swapchain(self.extent.width, self.extent.height, true)?;
                timings.surface_rebuild = started.filter(|_| rebuilt).map(|start| start.elapsed());
                return Ok(timings);
            }
            Err(error) => return Err(format!("acquire swapchain image: {error:?}")),
        };
        let started = measure.then(std::time::Instant::now);
        if let Some(range) = self.glyphs_dirty.take() {
            for frame in &mut self.frames {
                union_glyph_range(&mut frame.glyphs_dirty, range.start, range.end);
            }
        }
        if !self.uploaded_atlas {
            self.upload_atlas(
                self.atlas,
                self.atlas_initialized,
                Some(font.atlas_pixels()),
                &[],
                false,
            )?;
            self.atlas_initialized = true;
            self.upload_atlas(
                self.color_atlas,
                self.color_atlas_initialized,
                Some(font.color_atlas_pixels()),
                &[],
                true,
            )?;
            self.color_atlas_initialized = true;
            self.uploaded_atlas = true;
            self.uploaded_color_atlas = true;
            self.pending_glyph_uploads.clear();
        } else if !self.pending_glyph_uploads.is_empty() {
            let pending = std::mem::take(&mut self.pending_glyph_uploads);
            let (color_uploads, mask_uploads): (Vec<GlyphUpload>, Vec<GlyphUpload>) =
                pending.into_iter().partition(|upload| upload.color);
            if !mask_uploads.is_empty() {
                self.upload_atlas(self.atlas, true, None, &mask_uploads, false)?;
            }
            if !color_uploads.is_empty() {
                self.upload_atlas(
                    self.color_atlas,
                    self.uploaded_color_atlas,
                    None,
                    &color_uploads,
                    true,
                )?;
                self.uploaded_color_atlas = true;
            }
        }
        let cursor_visible = self.cursor_visible(terminal, cursor_blink_on);
        let frame = &mut self.frames[frame_index];
        unsafe { self.device.reset_fences(&[frame.fence]) }
            .map_err(vk_error("reset frame fence"))?;
        for row in 0..height {
            if frame.dirty_rows[row] {
                let start = row * width;
                let row_bytes = bytemuck::cast_slice(&self.gpu_cells[start..start + width]);
                // A frame fence has retired this mapped SSBO before the CPU copies its changed row.
                let destination = unsafe { frame.cells.mapped.add(start * size_of::<GpuCell>()) };
                unsafe {
                    ptr::copy_nonoverlapping(row_bytes.as_ptr(), destination, row_bytes.len())
                };
                frame.dirty_rows[row] = false;
            }
        }
        if let Some(range) = frame.glyphs_dirty.take() {
            if (range.end * size_of::<GpuGlyph>()) as u64 > frame.glyphs.size {
                return Err("font glyph table exceeds allocated GPU buffer".into());
            }
            let glyph_bytes = bytemuck::cast_slice(&self.gpu_glyphs[range.clone()]);
            // Glyph metadata only changes when the CPU atlas allocates a new glyph.
            // A frame fence has retired this mapped SSBO before the CPU copies its
            // changed entries, so only the reported range needs rewriting.
            // SAFETY: the bounds check guarantees `range.start * size_of::<GpuGlyph>()`
            // lies inside the mapped glyph buffer; `range` came from indices of
            // `gpu_glyphs`, so the source slice is valid and non-overlapping.
            let destination =
                unsafe { frame.glyphs.mapped.add(range.start * size_of::<GpuGlyph>()) };
            unsafe {
                ptr::copy_nonoverlapping(glyph_bytes.as_ptr(), destination, glyph_bytes.len())
            };
        }
        timings.upload = started.map(|start| start.elapsed());
        let started = measure.then(std::time::Instant::now);
        let selection_color = pack_rgb(self.palette.selection);
        let metrics = font.metrics();
        let selection = terminal.selection_cell_range();
        let background_color = pack_rgb(self.palette.background);
        let mut push = PushGrid {
            cols: width as u32,
            rows: height as u32,
            cell_width: metrics.width.saturating_add_signed(self.spacing[0]).max(1) as f32,
            cell_height: metrics.height.saturating_add_signed(self.spacing[1]).max(1) as f32,
            ascent: metrics.ascent as f32,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            cursor: (terminal.cursor().row * width + terminal.cursor().column) as u32,
            cursor_visible: u32::from(cursor_visible),
            selection_start: selection.map_or(u32::MAX, |range| range.0),
            selection_end: selection.map_or(u32::MAX, |range| range.1),
            cursor_style: if self.focused {
                push_cursor_style(terminal.modes().cursor_style)
            } else {
                3
            },
            selection_color,
            padding_x: self.padding[0],
            padding_y: self.padding[1],
            cursor_color: self.cursor_color.unwrap_or(u32::MAX),
            background_color,
            background_dense: 0,
        };
        let draw_background =
            self.background_coverage
                .mode(&self.gpu_cells, &push, background_color);
        push.background_dense = u32::from(draw_background == Some(BackgroundMode::Dense));
        // Per-image damage: every swapchain image is a separate target, so a
        // partial redraw is only valid for an image that still holds the
        // content it was last drawn with. The journal decides from each
        // image's own generation whether it may present unchanged; damage the
        // rows cannot express (cursor style, blink phase, selection, palette)
        // is recorded as an inexact generation instead.
        let blink = cursor_visible.then_some(cursor_blink_on);
        let blink_changed =
            blink.is_some() && self.last_blink.is_some_and(|last| blink != Some(last));
        self.last_blink = blink;
        // A blink phase change repaints only the cursor cell; the cursor is
        // exactly one row, so a one-row band is exact.
        let pending_damage = std::mem::take(&mut self.pending_damage);
        let blink_band;
        let damaged: &[DamageRows] = if blink_changed {
            let row = terminal.cursor().row;
            blink_band = [DamageRows::new(row as u32, row as u32 + 1)];
            &blink_band
        } else {
            &pending_damage
        };
        let non_row = std::mem::take(&mut self.pending_non_row_damage);
        self.damage_journal.advance(damaged, non_row);
        let update = if self.damage_disabled {
            Update::Full
        } else {
            self.damage_journal.update(image_index as usize)
        };
        let is_partial = matches!(update, Update::Partial(_));
        let update = match update {
            Update::Nothing => {
                // The acquired image already shows this generation: present
                // it unchanged instead of redrawing identical pixels. Empty
                // frames are still submitted to the queue:
                // - `image_available` is binary, and acquire just signaled it.
                //   It must be consumed before acquire can wait on it again,
                //   and the only way to consume it is a wait, so this empty
                //   submission waits on it.
                // - The acquire must be ordered before the present for this
                //   image; the present waits on `present_ready[image]`, which
                //   this submission signals.
                // - The frame fence was reset above; signaling it here lets
                //   this slot be reused.
                self.frame_index = (self.frame_index + 1) % FRAMES;
                let wait = [vk::SemaphoreSubmitInfo::default()
                    .semaphore(image_available)
                    .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
                let present_semaphore = self.present_ready[image_index as usize];
                let signal = [vk::SemaphoreSubmitInfo::default()
                    .semaphore(present_semaphore)
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
                let submit = [vk::SubmitInfo2::default()
                    .wait_semaphore_infos(&wait)
                    .signal_semaphore_infos(&signal)];
                unsafe { self.device.queue_submit2(self.queue, &submit, fence) }
                    .map_err(vk_error("submit present signal"))?;
                let swaps = [self.swapchain];
                let indices = [image_index];
                let present = vk::PresentInfoKHR::default()
                    .wait_semaphores(std::slice::from_ref(&present_semaphore))
                    .swapchains(&swaps)
                    .image_indices(&indices);
                timings.present_call = started.map(|start| start.elapsed());
                match unsafe { self.swapchain_loader.queue_present(self.queue, &present) } {
                    Ok(_) => return Ok(timings),
                    // Out of date: fall through with a full repaint on the
                    // rebuilt swapchain's next acquire.
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR | vk::Result::SUBOPTIMAL_KHR) => {
                        let rebuilt =
                            self.recreate_swapchain(self.extent.width, self.extent.height, true)?;
                        timings.surface_rebuild =
                            started.filter(|_| rebuilt).map(|start| start.elapsed());
                        return Ok(timings);
                    }
                    Err(error) => return Err(format!("present frame: {error:?}")),
                }
            }
            Update::Partial(partial_damage) => {
                let height_u32 = height as u32;
                let bands: Vec<DamageBandRect> = partial_damage
                    .bands()
                    .iter()
                    .filter_map(|band| {
                        let top = band.start.min(height_u32);
                        let bottom = band.end.min(height_u32);
                        if bottom <= top {
                            return None;
                        }
                        let y = push.padding_y + top * push.cell_height as u32;
                        Some(DamageBandRect {
                            rect: vk::Rect2D {
                                offset: vk::Offset2D { x: 0, y: y as i32 },
                                extent: vk::Extent2D {
                                    width: self.extent.width,
                                    height: ((bottom - top) * push.cell_height as u32)
                                        .min(self.extent.height.saturating_sub(y)),
                                },
                            },
                            first_instance: top * width as u32,
                            instances: (bottom - top) * width as u32,
                        })
                    })
                    .collect();
                Some((bands, vk::ImageLayout::PRESENT_SRC_KHR))
            }
            Update::Full => None,
        };
        let (damage, old_layout) = match update {
            Some((bands, layout)) => (Some(bands), layout),
            None => (None, vk::ImageLayout::UNDEFINED),
        };
        // Rows outside the scissored bands keep their previous pixels. The
        // journal only returns `Partial` for an image at most one generation
        // behind whose bands cover every row changed since, so those pixels
        // are exactly this generation's content.
        debug_assert!(
            damage.is_none() || is_partial,
            "partial redraw requires a live swapchain image"
        );
        record_frame(
            &self.device,
            frame,
            &FrameDraw {
                image: self.swapchain_images[image_index as usize],
                view: self.image_views[image_index as usize],
                background: self.background_pipeline,
                text: self.text_pipeline,
                layout: self.pipeline_layout,
                push,
                instances: count as u32,
                extent: self.extent,
                background_color,
                draw_background,
                final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
                readback: None,
                timestamps: self.gpu.as_ref().map(|gpu| (gpu, frame_index)),
                damage,
                old_layout,
            },
        )?;
        self.damage_journal.drawn(image_index as usize);
        let wait = [vk::SemaphoreSubmitInfo::default()
            .semaphore(frame.image_available)
            .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.command)];
        let present_semaphore = self.present_ready[image_index as usize];
        let signal = [vk::SemaphoreSubmitInfo::default()
            .semaphore(present_semaphore)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
        let submit = [vk::SubmitInfo2::default()
            .wait_semaphore_infos(&wait)
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(&signal)];
        unsafe { self.device.queue_submit2(self.queue, &submit, frame.fence) }
            .map_err(vk_error("submit frame"))?;
        timings.record_submit = started.map(|start| start.elapsed());
        let swaps = [self.swapchain];
        let indices = [image_index];
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(std::slice::from_ref(&present_semaphore))
            .swapchains(&swaps)
            .image_indices(&indices);
        let started = measure.then(std::time::Instant::now);
        let present_status = unsafe { self.swapchain_loader.queue_present(self.queue, &present) };
        timings.present_call = started.map(|start| start.elapsed());
        self.frame_index = (self.frame_index + 1) % FRAMES;
        match present_status {
            Ok(present_suboptimal) if !suboptimal && !present_suboptimal => {}
            Ok(_) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR | vk::Result::SUBOPTIMAL_KHR) => {
                let started = measure.then(std::time::Instant::now);
                let rebuilt =
                    self.recreate_swapchain(self.extent.width, self.extent.height, true)?;
                timings.surface_rebuild = started.filter(|_| rebuilt).map(|start| start.elapsed());
            }
            Err(error) => return Err(format!("present frame: {error:?}")),
        }
        Ok(timings)
    }

    /// Requests a full upload without forgetting the Vulkan image layout.
    pub fn invalidate_atlas(&mut self) {
        self.uploaded_atlas = false;
        self.uploaded_color_atlas = false;
        self.pending_glyph_uploads.clear();
    }

    /// Insets the cell grid without scaling glyph pixels or cell backgrounds.
    pub fn set_padding(&mut self, x: u32, y: u32) {
        if self.padding != [x, y] {
            self.pending_non_row_damage = true;
        }
        self.padding = [x, y];
    }

    /// Adjusts cell strides; font bearings and raster size stay unchanged.
    pub fn set_cell_spacing(&mut self, letters: i32, lines: i32) {
        if self.spacing != [letters, lines] {
            self.pending_non_row_damage = true;
        }
        self.spacing = [letters, lines];
    }

    /// Sets the glyph offset without changing cell geometry.
    pub fn set_glyph_offset(&mut self, x: i32, y: i32) {
        if (self.offset_x, self.offset_y) != (x, y) {
            self.pending_non_row_damage = true;
        }
        self.offset_x = x;
        self.offset_y = y;
    }

    /// Drops every cached glyph after a runtime font-size change so no stale
    /// metadata (old UVs, sizes, bearings) survives next to the new atlas.
    /// The next `render` re-rasterizes through the fresh `Font` cache and
    /// re-uploads both atlases and the glyph table, then returns to idle.
    pub fn invalidate_font(&mut self) {
        self.invalidate_atlas();
        self.pending_non_row_damage = true;
        self.gpu_glyphs.clear();
        self.gpu_glyphs.push(GpuGlyph::zeroed());
        self.gpu_cells.clear();
        self.background_coverage.reset(0);
        // The table was shortened to one zeroed entry; a stale per-frame range
        // could index past its end, so overwrite every frame's range as well.
        self.glyphs_dirty = Some(0..1);
        for frame in &mut self.frames {
            frame.glyphs_dirty = Some(0..1);
        }
        self.grid_size = None;
    }

    /// Reconciles the swapchain with the current surface after a window or pixel
    /// geometry change.
    ///
    /// Window geometry and font geometry are separate concerns: resizing a
    /// window changes how much of the terminal is visible, never how glyphs are
    /// rasterized, so this must not touch the font caches. `invalidate_font` is
    /// the explicit, font-only counterpart.
    ///
    /// The surface decides the real extent, so the live swapchain is reused
    /// whenever the surface would create an identical one. Repeated
    /// `ConfigureNotify` events carrying the same geometry therefore cost one
    /// surface query and no Vulkan work.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        self.recreate_swapchain(width, height, false).map(|_| ())
    }

    /// Returns a host interval only if surface resources were actually rebuilt.
    pub fn resize_with_timings(
        &mut self,
        width: u32,
        height: u32,
        measure: bool,
    ) -> Result<Option<std::time::Duration>, String> {
        let started = measure.then(std::time::Instant::now);
        let rebuilt = self.recreate_swapchain(width, height, false)?;
        Ok(started.filter(|_| rebuilt).map(|start| start.elapsed()))
    }

    /// Recreates the swapchain when the surface no longer matches it.
    ///
    /// `force` bypasses the reuse check and is used only where the presentation
    /// layer has already reported the swapchain unusable (`OUT_OF_DATE` or
    /// `SUBOPTIMAL` from acquire or present); there a fresh swapchain is needed
    /// even though the cached parameters still look identical.
    ///
    /// Returns whether a recreation happened. The early return happens before
    /// any image is acquired, so a reused swapchain can never leave a frame
    /// half-presented against a destroyed one.
    fn recreate_swapchain(&mut self, width: u32, height: u32, force: bool) -> Result<bool, String> {
        let context = SurfaceContext {
            device: &self.device,
            surface_loader: &self.surface_loader,
            swapchain_loader: &self.swapchain_loader,
            physical: self.physical,
            surface: self.surface,
            queue_family: self.queue_family,
        };
        let params = surface_parameters(&context, width, height, self.present_mode)?;
        if !force
            && params.present_mode == self.active_present
            && swapchain_can_be_reused(
                &params,
                self.extent,
                self.format,
                self.swapchain_images.len(),
            )
        {
            return Ok(false);
        }
        // A surface reporting no area cannot back a swapchain. Keep the live one
        // and let the next geometry event rebuild it once the surface is valid
        // again; creating here would fail and, on the present path, return an
        // error that takes the frontend down.
        if params.extent.width == 0 || params.extent.height == 0 {
            return Ok(false);
        }
        // The swapchain and its image views are still referenced by command
        // buffers that may be pending, so all device work must retire first.
        unsafe { self.device.device_wait_idle() }
            .map_err(vk_error("wait before swapchain resize"))?;
        let swap = create_swapchain(&context, &params)?;
        let present_ready = create_present_semaphores(&self.device, swap.images.len())?;
        let replacement_pipelines = if swap.format != self.format {
            Some((
                create_pipeline(
                    &self.device,
                    self.pipeline_layout,
                    swap.format,
                    include_bytes!(concat!(env!("OUT_DIR"), "/background.vert.spv")),
                    include_bytes!(concat!(env!("OUT_DIR"), "/background.frag.spv")),
                    false,
                )?,
                create_pipeline(
                    &self.device,
                    self.pipeline_layout,
                    swap.format,
                    include_bytes!(concat!(env!("OUT_DIR"), "/text.vert.spv")),
                    include_bytes!(concat!(env!("OUT_DIR"), "/text.frag.spv")),
                    true,
                )?,
            ))
        } else {
            None
        };
        unsafe {
            for semaphore in self.present_ready.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
            for view in self.image_views.drain(..) {
                self.device.destroy_image_view(view, None);
            }
            self.swapchain_loader
                .destroy_swapchain(self.swapchain, None);
            if let Some((background, text)) = replacement_pipelines {
                self.device.destroy_pipeline(self.background_pipeline, None);
                self.device.destroy_pipeline(self.text_pipeline, None);
                self.background_pipeline = background;
                self.text_pipeline = text;
            }
        }
        self.swapchain = swap.handle;
        self.swapchain_images = swap.images;
        self.image_views = swap.views;
        self.present_ready = present_ready;
        self.format = swap.format;
        self.extent = swap.extent;
        self.active_present = swap.present_mode;
        // A new swapchain (possibly with a different image count) starts from
        // unknown contents: the next acquire is a full redraw.
        self.damage_journal.reset(self.swapchain_images.len());
        self.last_blink = None;
        Ok(true)
    }

    /// Changes the requested present mode; the next swapchain recreation applies it.
    pub const fn set_present_mode(&mut self, mode: PresentMode) {
        self.present_mode = mode;
    }

    fn prepare_grid(
        &mut self,
        terminal: &mut Terminal,
        font: &mut Font,
        width: usize,
        height: usize,
        count: usize,
    ) -> Result<(), String> {
        let background = pack_rgb(self.palette.background);
        for replacement in [false, true] {
            let result = (|| {
                let mut grid_rebuilt = false;
                if self.grid_size != Some((width, height)) {
                    for frame in &mut self.frames {
                        frame.dirty_rows.fill(true);
                    }
                    self.grid_size = Some((width, height));
                    self.background_coverage.reset(height);
                    grid_rebuilt = true;
                }
                self.gpu_cells.resize(
                    count,
                    GpuCell {
                        glyph: u32::MAX,
                        fg: 0x00d8d8d8,
                        bg: 0x00181818,
                        flags: 0,
                        underline_color: u32::MAX,
                    },
                );
                if let Some(upload) = font.glyph('\u{fffd}', false, false)?.2 {
                    self.pending_glyph_uploads.push(upload);
                }
                let dirty = rows_to_rebuild(height, terminal.take_dirty_rows(), grid_rebuilt);
                self.pending_damage = damage_bands(&dirty);
                // Reused across every contextual cell of this pass: shaping
                // context fills them without allocating per cell.
                let mut pre_context = String::new();
                let mut post_context = String::new();
                for row in dirty {
                    for frame in &mut self.frames {
                        frame.dirty_rows[row] = true;
                    }
                    let mut painted = 0;
                    // HYPERNOVA opF: resolve the viewport row once per row,
                    // not once per column accessor call.
                    let visible = terminal.viewport_row(row);
                    let cells = visible.map_or(&[][..], |visible| visible.cells());
                    for column in 0..width {
                        let cell = cells.get(column).copied().unwrap_or(Cell::EMPTY);
                        let grapheme =
                            visible.and_then(|visible| visible.stored_grapheme_at(column));
                        let ch = char::from_u32(cell.content).unwrap_or('\u{fffd}');
                        let context = if Font::requires_contextual_shaping(ch) {
                            match visible {
                                Some(visible) => visible.fill_shaping_context(
                                    column,
                                    &mut pre_context,
                                    &mut post_context,
                                ),
                                None => {
                                    pre_context.clear();
                                    post_context.clear();
                                }
                            }
                            Some((pre_context.as_str(), post_context.as_str()))
                        } else {
                            None
                        };
                        self.gpu_cells[row * width + column] =
                            self.convert_cell(cell, grapheme, context, font, replacement)?;
                        self.gpu_cells[row * width + column].underline_color = visible
                            .and_then(|visible| visible.underline_color_at(column))
                            .map_or(u32::MAX, |value| color(&self.palette, value, true));
                        // Count in the same pass that wrote the cell; a second
                        // row scan would revisit every column for no new data.
                        if static_background_painted(
                            &self.gpu_cells[row * width + column],
                            background,
                        ) {
                            painted += 1;
                        }
                    }
                    self.background_coverage.update_row(row, painted);
                }
                Ok(())
            })();
            match result {
                Err(error) if error == CACHE_FULL && !replacement => {
                    // Rebuild all visible rows: old cells reference the discarded atlas.
                    font.invalidate_atlas();
                    self.invalidate_font();
                }
                other => return other,
            }
        }
        unreachable!("the second attempt always returns")
    }

    fn convert_cell(
        &mut self,
        cell: Cell,
        grapheme: Option<&str>,
        context: Option<(&str, &str)>,
        font: &mut Font,
        replacement: bool,
    ) -> Result<GpuCell, String> {
        let (pre_context, post_context) = context.unwrap_or(("", ""));
        if cell.content == 0 || cell.flags().contains(CellFlags::WIDE_SPACER) {
            return Ok(GpuCell {
                glyph: u32::MAX,
                fg: color(&self.palette, cell.fg, true),
                bg: color(&self.palette, cell.bg, false),
                flags: cell.flags,
                underline_color: u32::MAX,
            });
        }
        if let Some(graphic) = graphic_cell(cell, grapheme, &self.palette) {
            return Ok(graphic);
        }
        let ch = char::from_u32(cell.content).unwrap_or('\u{fffd}');
        let bold = cell.flags().contains(CellFlags::BOLD);
        let italic = cell.flags().contains(CellFlags::ITALIC);
        let (glyph, info, upload) = rasterize_cell(
            font,
            ch,
            grapheme,
            Some((pre_context, post_context)),
            bold,
            italic,
            replacement,
        )?;
        if let Some(upload) = upload {
            self.pending_glyph_uploads.push(upload);
        }
        let old_length = self.gpu_glyphs.len();
        // Grow the glyph table without truncating entries recorded for other
        // cells; `resize` would shrink it on cache hits with smaller indices.
        if self.gpu_glyphs.len() <= glyph as usize {
            self.gpu_glyphs
                .resize(glyph as usize + 1, GpuGlyph::zeroed());
        }
        let metadata = GpuGlyph {
            uv: [
                info.uv_min[0],
                info.uv_min[1],
                info.uv_max[0],
                info.uv_max[1],
            ],
            size_bearing: [info.size[0], info.size[1], info.bearing[0], info.bearing[1]],
            // The padding lane carries the color-atlas selector the text
            // shader reads; the std430 layout is unchanged.
            bearing_advance: [
                info.bearing[0],
                info.bearing[1],
                info.advance,
                u32::from(info.color) as f32,
            ],
        };
        let changed = self.gpu_glyphs[glyph as usize] != metadata;
        self.gpu_glyphs[glyph as usize] = metadata;
        if glyph as usize >= old_length {
            // `resize` zero-filled new slots; the GPU still holds older bytes
            // there, so the whole appended span must be uploaded.
            union_glyph_range(&mut self.glyphs_dirty, old_length, self.gpu_glyphs.len());
        } else if changed {
            union_glyph_range(&mut self.glyphs_dirty, glyph as usize, glyph as usize + 1);
        }
        Ok(GpuCell {
            glyph,
            fg: color(&self.palette, cell.fg, true),
            bg: color(&self.palette, cell.bg, false),
            flags: cell.flags,
            underline_color: u32::MAX,
        })
    }

    /// Uploads one atlas image: either a full replacement or incremental
    /// glyph regions. `color` selects RGBA8 validation for the color atlas;
    /// monochrome uploads use one byte per pixel.
    fn upload_atlas(
        &mut self,
        image: vk::Image,
        initialized: bool,
        full_atlas: Option<&[u8]>,
        uploads: &[GlyphUpload],
        color: bool,
    ) -> Result<(), String> {
        let mut staging_data = Vec::new();
        let mut regions = Vec::new();
        if let Some(pixels) = full_atlas {
            staging_data.extend_from_slice(pixels);
            regions.push(
                vk::BufferImageCopy::default()
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: ATLAS_SIZE,
                        height: ATLAS_SIZE,
                        depth: 1,
                    }),
            );
        } else {
            let bytes_per_pixel = if color { 4 } else { 1 };
            for upload in uploads {
                let expected = (upload.width as usize)
                    .checked_mul(upload.height as usize)
                    .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
                    .ok_or("glyph upload dimensions overflow")?;
                if upload.color != color
                    || upload.pixels.len() != expected
                    || upload
                        .x
                        .checked_add(upload.width)
                        .is_none_or(|right| right > ATLAS_SIZE)
                    || upload
                        .y
                        .checked_add(upload.height)
                        .is_none_or(|bottom| bottom > ATLAS_SIZE)
                {
                    return Err("font returned an invalid glyph atlas upload".into());
                }
                let aligned = staging_data
                    .len()
                    .checked_add(3)
                    .ok_or("glyph staging offset overflow")?
                    & !3;
                staging_data.resize(aligned, 0);
                let offset = staging_data.len() as u64;
                staging_data.extend_from_slice(&upload.pixels);
                regions.push(
                    vk::BufferImageCopy::default()
                        .buffer_offset(offset)
                        .image_subresource(
                            vk::ImageSubresourceLayers::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .layer_count(1),
                        )
                        .image_offset(vk::Offset3D {
                            x: upload.x as i32,
                            y: upload.y as i32,
                            z: 0,
                        })
                        .image_extent(vk::Extent3D {
                            width: upload.width,
                            height: upload.height,
                            depth: 1,
                        }),
                );
            }
        }
        if staging_data.len() as u64 > self.uploader.staging.size {
            return Err("font atlas exceeds Vulkan image size".into());
        }
        // A prior submission must retire before its staging bytes and command
        // buffer are reused. `pending` is false until a submit succeeds, so a
        // failed submit cannot leave an unsignaled fence to wait on forever.
        // SAFETY: `fence` is a valid fence owned by this renderer and no other
        // thread waits on it.
        if self.uploader.pending {
            unsafe {
                self.device
                    .wait_for_fences(&[self.uploader.fence], true, u64::MAX)
            }
            .map_err(vk_error("wait for atlas upload"))?;
        }
        let uploader = &mut self.uploader;
        let device = &self.device;
        // SAFETY: the fence wait above guarantees no in-flight transfer reads
        // this staging memory, and the size check bounds the write to the map.
        unsafe {
            ptr::copy_nonoverlapping(
                staging_data.as_ptr(),
                uploader.staging.mapped,
                staging_data.len(),
            )
        };
        // SAFETY: the fence wait retired the previous submission, so this
        // command buffer is not pending and can be reset and re-recorded; its
        // pool was created with RESET_COMMAND_BUFFER for exactly this reuse.
        unsafe {
            device.reset_command_buffer(uploader.command, vk::CommandBufferResetFlags::empty())
        }
        .map_err(vk_error("reset atlas upload command buffer"))?;
        // SAFETY: the reset above returns the buffer to the initial state from
        // which begin_command_buffer may be called.
        unsafe {
            device.begin_command_buffer(uploader.command, &vk::CommandBufferBeginInfo::default())
        }
        .map_err(vk_error("begin atlas upload"))?;
        if let Some(gpu) = &self.gpu {
            // The upload fence retired the previous transfer pair.
            gpu.reset_transfer(device);
            gpu.write_transfer_begin(device, uploader.command);
        }
        let to_transfer = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(if initialized {
                vk::PipelineStageFlags2::FRAGMENT_SHADER
            } else {
                vk::PipelineStageFlags2::NONE
            })
            .src_access_mask(if initialized {
                vk::AccessFlags2::SHADER_SAMPLED_READ
            } else {
                vk::AccessFlags2::NONE
            })
            .dst_stage_mask(vk::PipelineStageFlags2::COPY)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .old_layout(if initialized {
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
            } else {
                vk::ImageLayout::UNDEFINED
            })
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .image(image)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )];
        let dep = vk::DependencyInfo::default().image_memory_barriers(&to_transfer);
        unsafe { device.cmd_pipeline_barrier2(uploader.command, &dep) };
        unsafe {
            device.cmd_copy_buffer_to_image(
                uploader.command,
                uploader.staging.handle,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &regions,
            )
        };
        let to_sample = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
            .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image(image)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            )];
        let dep = vk::DependencyInfo::default().image_memory_barriers(&to_sample);
        unsafe { device.cmd_pipeline_barrier2(uploader.command, &dep) };
        if let Some(gpu) = &self.gpu {
            gpu.write_transfer_end(device, uploader.command);
        }
        unsafe { device.end_command_buffer(uploader.command) }
            .map_err(vk_error("finish atlas upload"))?;
        // Reset immediately before submitting. A failed submit leaves the
        // fence unsignaled; `pending` stays false so the next call skips its
        // entry wait and resubmits instead of blocking forever.
        unsafe { device.reset_fences(&[uploader.fence]) }
            .map_err(vk_error("reset atlas upload fence"))?;
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(uploader.command)];
        let submit = [vk::SubmitInfo2::default().command_buffer_infos(&cmds)];
        // SAFETY: the command buffer was recorded for this queue family and its
        // prior submission has retired; the fence serializes later uploads.
        if let Err(error) = unsafe { device.queue_submit2(self.queue, &submit, uploader.fence) } {
            return Err(vk_error("upload glyph atlas")(error));
        }
        uploader.pending = true;
        // Waiting on the fence replaces a whole-queue idle and makes the
        // staging bytes safe to overwrite on the next call.
        // SAFETY: the fence is valid and the only waiter is this thread.
        unsafe { device.wait_for_fences(&[uploader.fence], true, u64::MAX) }
            .map_err(vk_error("wait for atlas upload"))?;
        uploader.pending = false;
        let slot = self.frame_index;
        if let Some(gpu) = &mut self.gpu {
            gpu.collect_transfer(&self.device, slot)?;
        }
        Ok(())
    }
}

impl Drop for OffscreenRenderer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if let Some(gpu) = &self.gpu {
                gpu.destroy(&self.device);
            }
            for frame in self.frames.drain(..) {
                destroy_buffer(&self.device, &frame.cells);
                destroy_buffer(&self.device, &frame.glyphs);
                self.device.destroy_fence(frame.fence, None);
                self.device.destroy_semaphore(frame.image_available, None);
                self.device.destroy_command_pool(frame.command_pool, None);
            }
            self.device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device.destroy_pipeline(self.text_pipeline, None);
            self.device.destroy_pipeline(self.background_pipeline, None);
            self.device
                .destroy_pipeline_layout(self.pipeline_layout, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            self.device.destroy_sampler(self.atlas_sampler, None);
            self.device.destroy_image_view(self.atlas_view, None);
            self.device.destroy_image(self.atlas, None);
            self.device.free_memory(self.atlas_memory, None);
            self.device.destroy_sampler(self.color_atlas_sampler, None);
            self.device.destroy_image_view(self.color_atlas_view, None);
            self.device.destroy_image(self.color_atlas, None);
            self.device.free_memory(self.color_atlas_memory, None);
            self.device.destroy_image_view(self.target_view, None);
            self.device.destroy_image(self.target, None);
            self.device.free_memory(self.target_memory, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

fn choose_offscreen_device(instance: &Instance) -> Result<(vk::PhysicalDevice, u32), String> {
    for physical in unsafe { instance.enumerate_physical_devices() }
        .map_err(vk_error("enumerate offscreen Vulkan devices"))?
    {
        let properties = unsafe { instance.get_physical_device_properties(physical) };
        if properties.api_version < vk::API_VERSION_1_3 {
            continue;
        }
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut features13);
        unsafe { instance.get_physical_device_features2(physical, &mut features) };
        if features13.dynamic_rendering != vk::TRUE || features13.synchronization2 != vk::TRUE {
            continue;
        }
        if features13.shader_demote_to_helper_invocation != vk::TRUE {
            continue;
        }
        if let Some((index, _)) =
            unsafe { instance.get_physical_device_queue_family_properties(physical) }
                .iter()
                .enumerate()
                .find(|(_, family)| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        {
            return Ok((physical, index as u32));
        }
    }
    Err("no Vulkan 1.3 device has dynamic rendering, synchronization2, shader demote and a graphics queue".into())
}

fn create_offscreen_target(
    instance: &Instance,
    device: &Device,
    physical: vk::PhysicalDevice,
    width: u32,
    height: u32,
) -> Result<(vk::Image, vk::DeviceMemory, vk::ImageView), String> {
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::R8G8B8A8_UNORM)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe { device.create_image(&info, None) }
        .map_err(vk_error("create offscreen color image"))?;
    let requirements = unsafe { device.get_image_memory_requirements(image) };
    let memory_index = memory_type(
        instance,
        physical,
        requirements.memory_type_bits,
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
    )?;
    let allocation = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(memory_index);
    let memory = unsafe { device.allocate_memory(&allocation, None) }
        .map_err(vk_error("allocate offscreen color image"))?;
    unsafe { device.bind_image_memory(image, memory, 0) }
        .map_err(vk_error("bind offscreen color image"))?;
    let view_info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(vk::Format::R8G8B8A8_UNORM)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        );
    let view = unsafe { device.create_image_view(&view_info, None) }
        .map_err(vk_error("create offscreen color view"))?;
    Ok((image, memory, view))
}

fn rasterize_cell(
    font: &mut Font,
    ch: char,
    grapheme: Option<&str>,
    context: Option<(&str, &str)>,
    bold: bool,
    italic: bool,
    replacement: bool,
) -> Result<(u32, GlyphInfo, Option<GlyphUpload>), String> {
    let (pre, post) = context.unwrap_or(("", ""));
    let result = match grapheme {
        Some(text) => font.glyph_text_with_context(text, pre, post, bold, italic),
        None if !pre.is_empty() || !post.is_empty() => {
            font.glyph_text_with_context(&ch.to_string(), pre, post, bold, italic)
        }
        None => font.glyph(ch, bold, italic),
    };
    match result {
        // An oversized visible working set gets a visible replacement, never
        // a permanently cached blank. The replacement was reserved beforehand.
        Err(error) if replacement && error == CACHE_FULL => font.glyph('\u{fffd}', false, false),
        other => other,
    }
}

fn upload_offscreen_atlas(
    context: AtlasUploadContext<'_>,
    pixels: &[u8],
    color: bool,
    initialized: bool,
) -> Result<(), String> {
    let bytes_per_pixel = if color { 4 } else { 1 };
    let expected = (ATLAS_SIZE * ATLAS_SIZE) as usize * bytes_per_pixel;
    if pixels.len() != expected {
        return Err("font atlas byte count does not match the Vulkan atlas extent".into());
    }
    let upload = GlyphUpload {
        x: 0,
        y: 0,
        width: ATLAS_SIZE,
        height: ATLAS_SIZE,
        pixels: pixels.to_vec(),
        color,
    };
    upload_atlas_regions(context, &[upload], initialized)
}

fn upload_atlas_regions(
    context: AtlasUploadContext<'_>,
    uploads: &[GlyphUpload],
    initialized: bool,
) -> Result<(), String> {
    let AtlasUploadContext {
        instance,
        device,
        physical,
        queue,
        queue_family,
        atlas,
    } = context;
    let mut data = Vec::new();
    let mut regions = Vec::with_capacity(uploads.len());
    for upload in uploads {
        let bytes_per_pixel = if upload.color { 4 } else { 1 };
        let expected = (upload.width as usize)
            .checked_mul(upload.height as usize)
            .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
            .ok_or("atlas upload dimensions overflow")?;
        if upload.width == 0
            || upload.height == 0
            || upload.pixels.len() != expected
            || upload
                .x
                .checked_add(upload.width)
                .is_none_or(|right| right > ATLAS_SIZE)
            || upload
                .y
                .checked_add(upload.height)
                .is_none_or(|bottom| bottom > ATLAS_SIZE)
        {
            return Err("glyph upload is outside the glyph atlas".into());
        }
        let offset = data.len().checked_add(3).ok_or("atlas offset overflow")? & !3;
        data.resize(offset, 0);
        data.extend_from_slice(&upload.pixels);
        regions.push(
            vk::BufferImageCopy::default()
                .buffer_offset(offset as u64)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_offset(vk::Offset3D {
                    x: upload.x as i32,
                    y: upload.y as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: upload.width,
                    height: upload.height,
                    depth: 1,
                }),
        );
    }
    let staging = create_buffer(
        instance,
        device,
        physical,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        data.len().max(1) as u64,
        vk::BufferUsageFlags::TRANSFER_SRC,
    )?;
    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), staging.mapped, data.len()) };
    let pool = unsafe {
        device.create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .queue_family_index(queue_family)
                .flags(vk::CommandPoolCreateFlags::TRANSIENT),
            None,
        )
    }
    .map_err(vk_error("create atlas upload command pool"))?;
    let command = unsafe {
        device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )
    }
    .map_err(vk_error("allocate atlas upload command buffer"))?[0];
    unsafe {
        device.begin_command_buffer(
            command,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )
    }
    .map_err(vk_error("begin atlas upload command buffer"))?;
    let to_copy = [vk::ImageMemoryBarrier2::default()
        .src_stage_mask(if initialized {
            vk::PipelineStageFlags2::FRAGMENT_SHADER
        } else {
            vk::PipelineStageFlags2::NONE
        })
        .src_access_mask(if initialized {
            vk::AccessFlags2::SHADER_SAMPLED_READ
        } else {
            vk::AccessFlags2::NONE
        })
        .dst_stage_mask(vk::PipelineStageFlags2::COPY)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .old_layout(if initialized {
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        } else {
            vk::ImageLayout::UNDEFINED
        })
        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .image(atlas)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        )];
    unsafe {
        device.cmd_pipeline_barrier2(
            command,
            &vk::DependencyInfo::default().image_memory_barriers(&to_copy),
        );
        device.cmd_copy_buffer_to_image(
            command,
            staging.handle,
            atlas,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &regions,
        );
    }
    let to_sample = [vk::ImageMemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::COPY)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
        .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .image(atlas)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        )];
    unsafe {
        device.cmd_pipeline_barrier2(
            command,
            &vk::DependencyInfo::default().image_memory_barriers(&to_sample),
        );
        device.end_command_buffer(command)
    }
    .map_err(vk_error("finish atlas upload command buffer"))?;
    let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(command)];
    let submits = [vk::SubmitInfo2::default().command_buffer_infos(&commands)];
    unsafe {
        device
            .queue_submit2(queue, &submits, vk::Fence::null())
            .and_then(|_| device.queue_wait_idle(queue))
    }
    .map_err(vk_error("submit atlas upload"))?;
    unsafe { device.destroy_command_pool(pool, None) };
    destroy_buffer(device, &staging);
    Ok(())
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if let Some(gpu) = &self.gpu {
                gpu.destroy(&self.device);
            }
            // The uploader is shared by every atlas upload; retire it before
            // the device so no submission can still reference its resources.
            destroy_buffer(&self.device, &self.uploader.staging);
            self.device
                .destroy_command_pool(self.uploader.command_pool, None);
            self.device.destroy_fence(self.uploader.fence, None);
            for frame in self.frames.drain(..) {
                destroy_buffer(&self.device, &frame.cells);
                destroy_buffer(&self.device, &frame.glyphs);
                self.device.destroy_fence(frame.fence, None);
                self.device.destroy_semaphore(frame.image_available, None);
                self.device.destroy_command_pool(frame.command_pool, None);
            }
            for semaphore in self.present_ready.drain(..) {
                self.device.destroy_semaphore(semaphore, None);
            }
            self.device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device.destroy_pipeline(self.text_pipeline, None);
            self.device.destroy_pipeline(self.background_pipeline, None);
            self.device
                .destroy_pipeline_layout(self.pipeline_layout, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            self.device.destroy_sampler(self.atlas_sampler, None);
            self.device.destroy_image_view(self.atlas_view, None);
            self.device.destroy_image(self.atlas, None);
            self.device.free_memory(self.atlas_memory, None);
            self.device.destroy_sampler(self.color_atlas_sampler, None);
            self.device.destroy_image_view(self.color_atlas_view, None);
            self.device.destroy_image(self.color_atlas, None);
            self.device.free_memory(self.color_atlas_memory, None);
            for view in self.image_views.drain(..) {
                self.device.destroy_image_view(view, None);
            }
            self.swapchain_loader
                .destroy_swapchain(self.swapchain, None);
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

fn choose_device(
    instance: &Instance,
    surface: &ash::khr::surface::Instance,
    handle: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, u32), String> {
    for physical in unsafe { instance.enumerate_physical_devices() }
        .map_err(vk_error("enumerate Vulkan devices"))?
    {
        let props = unsafe { instance.get_physical_device_properties(physical) };
        if props.api_version < vk::API_VERSION_1_3 {
            continue;
        }
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut features13);
        unsafe { instance.get_physical_device_features2(physical, &mut features) };
        if features13.dynamic_rendering != vk::TRUE || features13.synchronization2 != vk::TRUE {
            continue;
        }
        if features13.shader_demote_to_helper_invocation != vk::TRUE {
            continue;
        }
        let extensions = unsafe { instance.enumerate_device_extension_properties(physical) }
            .map_err(vk_error("enumerate device extensions"))?;
        if !extensions.iter().any(|ext| unsafe { CStr::from_ptr(ext.extension_name.as_ptr()) } == ash::khr::swapchain::NAME) { continue; }
        for (index, family) in
            unsafe { instance.get_physical_device_queue_family_properties(physical) }
                .iter()
                .enumerate()
        {
            if !family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                continue;
            }
            let present = unsafe {
                surface.get_physical_device_surface_support(physical, index as u32, handle)
            }
            .map_err(vk_error("query presentation support"))?;
            if present {
                return Ok((physical, index as u32));
            }
        }
    }
    Err("no Vulkan 1.3 physical device supports graphics and XCB presentation".into())
}

/// Surface parameters a swapchain would be created with right now.
///
/// On X11 `caps.current_extent` is authoritative and the requested
/// `width`/`height` are only a hint for surfaces that report no fixed extent,
/// which is why a redundant `ConfigureNotify` cannot be recognised from the
/// numbers the caller passes in. These are the values the surface decides.
struct SurfaceParameters {
    extent: vk::Extent2D,
    format: vk::Format,
    color_space: vk::ColorSpaceKHR,
    image_count: u32,
    pre_transform: vk::SurfaceTransformFlagsKHR,
    present_mode: vk::PresentModeKHR,
}

/// Queries the surface for the parameters a swapchain would be created with.
///
/// This is a pure query: it performs no Vulkan work and no device wait, so it
/// is cheap enough to run on every `ConfigureNotify` to find out whether a
/// recreation would actually differ from the live swapchain.
fn surface_parameters(
    context: &SurfaceContext<'_>,
    width: u32,
    height: u32,
    requested: PresentMode,
) -> Result<SurfaceParameters, String> {
    let SurfaceContext {
        device: _,
        surface_loader,
        swapchain_loader: _,
        physical,
        surface,
        queue_family: _,
    } = context;
    let caps =
        unsafe { surface_loader.get_physical_device_surface_capabilities(*physical, *surface) }
            .map_err(vk_error("query surface capabilities"))?;
    let formats =
        unsafe { surface_loader.get_physical_device_surface_formats(*physical, *surface) }
            .map_err(vk_error("query surface formats"))?;
    let selected_format = formats
        .iter()
        .find(|item| item.format == vk::Format::B8G8R8A8_UNORM)
        .or(formats.first())
        .ok_or("XCB surface has no supported image format")?;
    let extent = if caps.current_extent.width != u32::MAX {
        caps.current_extent
    } else {
        vk::Extent2D {
            width: width.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
            height: height.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
        }
    };
    let image_count = (caps.min_image_count + 1).min(if caps.max_image_count == 0 {
        u32::MAX
    } else {
        caps.max_image_count
    });
    let modes =
        unsafe { surface_loader.get_physical_device_surface_present_modes(*physical, *surface) }
            .map_err(vk_error("query surface present modes"))?;
    // FIFO is mandatory for every surface; anything else must be advertised.
    let present_mode = if modes.contains(&requested.vulkan()) {
        requested.vulkan()
    } else {
        vk::PresentModeKHR::FIFO
    };
    Ok(SurfaceParameters {
        extent,
        format: selected_format.format,
        color_space: selected_format.color_space,
        image_count,
        pre_transform: caps.current_transform,
        present_mode,
    })
}

/// Decides whether the live swapchain can back another frame for `params`.
///
/// Pure, so the invariant is testable without a GPU: the swapchain is only
/// reusable when the surface would create an identical one, and a surface that
/// currently reports no area can never back a swapchain at all.
fn swapchain_can_be_reused(
    params: &SurfaceParameters,
    extent: vk::Extent2D,
    format: vk::Format,
    images: usize,
) -> bool {
    params.extent.width != 0
        && params.extent.height != 0
        && params.extent == extent
        && params.format == format
        && params.image_count == images as u32
}

fn create_swapchain(
    context: &SurfaceContext<'_>,
    params: &SurfaceParameters,
) -> Result<SwapchainState, String> {
    let SurfaceContext {
        device,
        surface_loader: _,
        swapchain_loader: loader,
        physical: _,
        surface,
        queue_family: family,
    } = context;
    let families = [*family];
    let info = vk::SwapchainCreateInfoKHR::default()
        .surface(*surface)
        .min_image_count(params.image_count)
        .image_format(params.format)
        .image_color_space(params.color_space)
        .image_extent(params.extent)
        .image_array_layers(1)
        .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
        .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
        .queue_family_indices(&families)
        .pre_transform(params.pre_transform)
        .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
        .present_mode(params.present_mode)
        .clipped(true);
    let swapchain =
        unsafe { loader.create_swapchain(&info, None) }.map_err(vk_error("create swapchain"))?;
    let images = unsafe { loader.get_swapchain_images(swapchain) }
        .map_err(vk_error("get swapchain images"))?;
    let mut views = Vec::new();
    for image in &images {
        let view_info = vk::ImageViewCreateInfo::default()
            .image(*image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(params.format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1),
            );
        views.push(
            unsafe { device.create_image_view(&view_info, None) }
                .map_err(vk_error("create swapchain image view"))?,
        );
    }
    Ok(SwapchainState {
        handle: swapchain,
        images,
        views,
        format: params.format,
        extent: params.extent,
        present_mode: params.present_mode,
    })
}

fn create_descriptor_layout(device: &Device) -> Result<vk::DescriptorSetLayout, String> {
    let bindings = [
        vk::DescriptorSetLayoutBinding::default()
            .binding(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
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
    ];
    let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    unsafe { device.create_descriptor_set_layout(&info, None) }
        .map_err(vk_error("create descriptor layout"))
}

fn create_pipeline(
    device: &Device,
    layout: vk::PipelineLayout,
    format: vk::Format,
    vert_bytes: &[u8],
    frag_bytes: &[u8],
    blend: bool,
) -> Result<vk::Pipeline, String> {
    let vert_words = ash::util::read_spv(&mut std::io::Cursor::new(vert_bytes))
        .map_err(|error| format!("read vertex shader: {error}"))?;
    let frag_words = ash::util::read_spv(&mut std::io::Cursor::new(frag_bytes))
        .map_err(|error| format!("read fragment shader: {error}"))?;
    let vert = unsafe {
        device.create_shader_module(
            &vk::ShaderModuleCreateInfo::default().code(&vert_words),
            None,
        )
    }
    .map_err(vk_error("create vertex shader"))?;
    let frag = unsafe {
        device.create_shader_module(
            &vk::ShaderModuleCreateInfo::default().code(&frag_words),
            None,
        )
    }
    .map_err(vk_error("create fragment shader"))?;
    let entry = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(entry),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag)
            .name(entry),
    ];
    let vertex = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    // Palette channels stay untransformed; the selected swapchain format owns output conversion.
    let blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(blend)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend_state =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachment);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let rendering = [vk::Format::from_raw(format.as_raw())];
    let mut render_info =
        vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&rendering);
    let info = [vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .color_blend_state(&blend_state)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut render_info)];
    let result =
        unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &info, None) }
            .map(|pipelines| pipelines[0])
            .map_err(|(_, error)| format!("create graphics pipeline: {error:?}"));
    unsafe {
        device.destroy_shader_module(vert, None);
        device.destroy_shader_module(frag, None);
    }
    result
}

fn create_descriptor_pool(device: &Device) -> Result<vk::DescriptorPool, String> {
    let sizes = [
        vk::DescriptorPoolSize {
            ty: vk::DescriptorType::STORAGE_BUFFER,
            descriptor_count: (FRAMES * 2) as u32,
        },
        vk::DescriptorPoolSize {
            ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            descriptor_count: (FRAMES * 2) as u32,
        },
    ];
    let info = vk::DescriptorPoolCreateInfo::default()
        .max_sets(FRAMES as u32)
        .pool_sizes(&sizes);
    unsafe { device.create_descriptor_pool(&info, None) }
        .map_err(vk_error("create descriptor pool"))
}

fn create_present_semaphores(
    device: &Device,
    image_count: usize,
) -> Result<Vec<vk::Semaphore>, String> {
    let info = vk::SemaphoreCreateInfo::default();
    (0..image_count)
        .map(|_| {
            unsafe { device.create_semaphore(&info, None) }
                .map_err(vk_error("create swapchain presentation semaphore"))
        })
        .collect()
}

fn create_frames(setup: FrameSetup<'_>) -> Result<Vec<Frame>, String> {
    let FrameSetup {
        instance,
        device,
        physical,
        queue_family,
        pool,
        layout,
        atlas_view,
        sampler,
        color_atlas_view,
        color_sampler,
    } = setup;
    let layouts = [layout; FRAMES];
    let allocation = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(pool)
        .set_layouts(&layouts);
    let sets = unsafe { device.allocate_descriptor_sets(&allocation) }
        .map_err(vk_error("allocate frame descriptors"))?;
    let mut frames = Vec::new();
    for set in sets {
        let command_pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = unsafe { device.create_command_pool(&command_pool_info, None) }
            .map_err(vk_error("create frame command pool"))?;
        let command_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let command = unsafe { device.allocate_command_buffers(&command_info) }
            .map_err(vk_error("allocate frame command buffer"))?[0];
        let semaphore_info = vk::SemaphoreCreateInfo::default();
        let image_available = unsafe { device.create_semaphore(&semaphore_info, None) }
            .map_err(vk_error("create acquire semaphore"))?;
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let fence = unsafe { device.create_fence(&fence_info, None) }
            .map_err(vk_error("create frame fence"))?;
        let cells = create_buffer(
            instance,
            device,
            physical,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            (MAX_COLS * MAX_ROWS * size_of::<GpuCell>()) as u64,
            vk::BufferUsageFlags::STORAGE_BUFFER,
        )?;
        let glyphs = create_buffer(
            instance,
            device,
            physical,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            65536 * size_of::<GpuGlyph>() as u64,
            vk::BufferUsageFlags::STORAGE_BUFFER,
        )?;
        let cell_info = [vk::DescriptorBufferInfo::default()
            .buffer(cells.handle)
            .offset(0)
            .range(cells.size)];
        let glyph_info = [vk::DescriptorBufferInfo::default()
            .buffer(glyphs.handle)
            .offset(0)
            .range(glyphs.size)];
        let image_info = [vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(atlas_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let color_image_info = [vk::DescriptorImageInfo::default()
            .sampler(color_sampler)
            .image_view(color_atlas_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&cell_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&glyph_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(3)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&image_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(4)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&color_image_info),
        ];
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        frames.push(Frame {
            command_pool,
            command,
            image_available,
            fence,
            cells,
            glyphs,
            descriptors: set,
            dirty_rows: vec![true; MAX_ROWS],
            glyphs_dirty: Some(0..1),
        });
    }
    Ok(frames)
}

fn create_atlas(
    instance: &Instance,
    device: &Device,
    physical: vk::PhysicalDevice,
    format: vk::Format,
) -> Result<(vk::Image, vk::DeviceMemory, vk::ImageView, vk::Sampler), String> {
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(format)
        .extent(vk::Extent3D {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe { device.create_image(&info, None) }
        .map_err(vk_error("create glyph atlas image"))?;
    let requirements = unsafe { device.get_image_memory_requirements(image) };
    let index = memory_type(
        instance,
        physical,
        requirements.memory_type_bits,
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
    )?;
    let allocation = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(index);
    let memory = unsafe { device.allocate_memory(&allocation, None) }
        .map_err(vk_error("allocate glyph atlas memory"))?;
    unsafe { device.bind_image_memory(image, memory, 0) }
        .map_err(vk_error("bind glyph atlas memory"))?;
    let view_info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(format)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1),
        );
    let view = unsafe { device.create_image_view(&view_info, None) }
        .map_err(vk_error("create atlas view"))?;
    let sampler_info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::LINEAR)
        .min_filter(vk::Filter::LINEAR)
        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .max_lod(1.0);
    let sampler = unsafe { device.create_sampler(&sampler_info, None) }
        .map_err(vk_error("create atlas sampler"))?;
    Ok((image, memory, view, sampler))
}

fn create_buffer(
    instance: &Instance,
    device: &Device,
    physical: vk::PhysicalDevice,
    memory_flags: vk::MemoryPropertyFlags,
    size: u64,
    usage: vk::BufferUsageFlags,
) -> Result<Buffer, String> {
    let info = vk::BufferCreateInfo::default()
        .size(size)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let handle =
        unsafe { device.create_buffer(&info, None) }.map_err(vk_error("create Vulkan buffer"))?;
    let requirements = unsafe { device.get_buffer_memory_requirements(handle) };
    let index = match memory_type(
        instance,
        physical,
        requirements.memory_type_bits,
        memory_flags,
    ) {
        Ok(index) => index,
        Err(error) => {
            unsafe { device.destroy_buffer(handle, None) };
            return Err(error);
        }
    };
    let allocation = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(index);
    let memory = match unsafe { device.allocate_memory(&allocation, None) } {
        Ok(memory) => memory,
        Err(error) => {
            unsafe { device.destroy_buffer(handle, None) };
            return Err(format!("allocate Vulkan buffer memory: {error:?}"));
        }
    };
    if let Err(error) = unsafe { device.bind_buffer_memory(handle, memory, 0) } {
        unsafe {
            device.free_memory(memory, None);
            device.destroy_buffer(handle, None);
        }
        return Err(format!("bind Vulkan buffer memory: {error:?}"));
    }
    let mapped = match unsafe { device.map_memory(memory, 0, size, vk::MemoryMapFlags::empty()) } {
        Ok(mapped) => mapped.cast(),
        Err(error) => {
            unsafe {
                device.free_memory(memory, None);
                device.destroy_buffer(handle, None);
            }
            return Err(format!("map Vulkan buffer memory: {error:?}"));
        }
    };
    Ok(Buffer {
        handle,
        memory,
        mapped,
        size,
    })
}

fn memory_type(
    instance: &Instance,
    physical: vk::PhysicalDevice,
    bits: u32,
    flags: vk::MemoryPropertyFlags,
) -> Result<u32, String> {
    let properties = unsafe { instance.get_physical_device_memory_properties(physical) };
    (0..properties.memory_type_count)
        .find(|index| {
            bits & (1 << index) != 0
                && properties.memory_types[*index as usize]
                    .property_flags
                    .contains(flags)
        })
        .ok_or_else(|| format!("no Vulkan memory type supports {flags:?}"))
}
fn destroy_buffer(device: &Device, buffer: &Buffer) {
    unsafe {
        device.unmap_memory(buffer.memory);
        device.destroy_buffer(buffer.handle, None);
        device.free_memory(buffer.memory, None);
    }
}

/// Allocates the long-lived staging buffer, individually resettable command
/// buffer, and pre-signaled fence used by every `Renderer::upload_atlas` call.
/// Each failure unwinds the resources created before it.
fn create_atlas_uploader(
    instance: &Instance,
    device: &Device,
    physical: vk::PhysicalDevice,
    queue_family: u32,
) -> Result<AtlasUploader, String> {
    let staging = create_buffer(
        instance,
        device,
        physical,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        UPLOAD_STAGING_SIZE,
        vk::BufferUsageFlags::TRANSFER_SRC,
    )?;
    let pool_info = vk::CommandPoolCreateInfo::default()
        .queue_family_index(queue_family)
        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
    // SAFETY: `queue_family` is the graphics family used by this device's queue.
    let command_pool = match unsafe { device.create_command_pool(&pool_info, None) } {
        Ok(pool) => pool,
        Err(error) => {
            destroy_buffer(device, &staging);
            return Err(vk_error("create atlas upload command pool")(error));
        }
    };
    let alloc = vk::CommandBufferAllocateInfo::default()
        .command_pool(command_pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(1);
    // SAFETY: `command_pool` is live and permits individual command reuse.
    let command = match unsafe { device.allocate_command_buffers(&alloc) } {
        Ok(buffers) => buffers[0],
        Err(error) => {
            // SAFETY: no command buffer was allocated and no work is pending.
            unsafe { device.destroy_command_pool(command_pool, None) };
            destroy_buffer(device, &staging);
            return Err(vk_error("allocate atlas upload command buffer")(error));
        }
    };
    let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
    // SAFETY: a fence has no queue or command-buffer dependencies at creation.
    let fence = match unsafe { device.create_fence(&fence_info, None) } {
        Ok(fence) => fence,
        Err(error) => {
            // SAFETY: the pool is live and has no pending submissions.
            unsafe { device.destroy_command_pool(command_pool, None) };
            destroy_buffer(device, &staging);
            return Err(vk_error("create atlas upload fence")(error));
        }
    };
    Ok(AtlasUploader {
        staging,
        command_pool,
        command,
        fence,
        pending: false,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackgroundMode {
    Sparse,
    Dense,
}

/// Cached static background coverage. Cursor and selection are dynamic, so a
/// blink or selection change does not rescan the entire (unchanged) grid.
#[derive(Default)]
struct BackgroundCoverage {
    row_counts: Vec<usize>,
    total: usize,
}

impl BackgroundCoverage {
    fn reset(&mut self, rows: usize) {
        self.row_counts.clear();
        self.row_counts.resize(rows, 0);
        self.total = 0;
    }

    fn update_row(&mut self, row: usize, painted: usize) {
        self.total = self.total - self.row_counts[row] + painted;
        self.row_counts[row] = painted;
    }

    fn mode(&self, cells: &[GpuCell], push: &PushGrid, background: u32) -> Option<BackgroundMode> {
        let threshold = cells.len() / 4;
        if self.total > threshold {
            return Some(BackgroundMode::Dense);
        }
        let mut painted = self.total;
        let selection = (push.selection_start != u32::MAX)
            .then_some(push.selection_start as usize..=push.selection_end as usize)
            .filter(|range| !range.is_empty() && *range.start() < cells.len());
        if let Some(selection) = selection.as_ref() {
            let end = (*selection.end()).min(cells.len() - 1);
            // Selected cells alone can force dense shading. This also bounds
            // the per-frame selection scan to at most 25% of the grid.
            if end - *selection.start() + 1 > threshold {
                return Some(BackgroundMode::Dense);
            }
            for cell in &cells[*selection.start()..=end] {
                if !static_background_painted(cell, background) {
                    painted += 1;
                    if painted > threshold {
                        return Some(BackgroundMode::Dense);
                    }
                }
            }
        }
        if push.cursor_visible != 0 {
            let cursor = push.cursor as usize;
            if let Some(cell) = cells.get(cursor)
                && !selection
                    .as_ref()
                    .is_some_and(|range| range.contains(&cursor))
                && !static_background_painted(cell, background)
            {
                painted += 1;
            }
        }
        match painted {
            0 => None,
            _ if painted > threshold => Some(BackgroundMode::Dense),
            _ => Some(BackgroundMode::Sparse),
        }
    }
}

fn static_background_painted(cell: &GpuCell, background: u32) -> bool {
    let flags = CellFlags::from_bits_retain(cell.flags);
    let color = if flags.contains(CellFlags::INVERSE) {
        cell.fg
    } else {
        cell.bg
    };
    color != background
        || (!flags.contains(CellFlags::HIDDEN)
            && (flags.contains(CellFlags::UNDERLINE) || flags.contains(CellFlags::STRIKETHROUGH)))
}

/// Keep sparse fragment work local, without instancing an entire colored TUI.
fn background_mode(cells: &[GpuCell], push: &PushGrid, background: u32) -> Option<BackgroundMode> {
    let mut painted = 0;
    for (index, cell) in cells.iter().enumerate() {
        let index = index as u32;
        if static_background_painted(cell, background)
            || (push.cursor_visible != 0 && index == push.cursor)
            || (push.selection_start != u32::MAX
                && index >= push.selection_start
                && index <= push.selection_end)
        {
            painted += 1;
            if painted > cells.len() / 4 {
                return Some(BackgroundMode::Dense);
            }
        }
    }
    (painted != 0).then_some(BackgroundMode::Sparse)
}

fn record_frame(device: &Device, frame: &Frame, draw: &FrameDraw) -> Result<(), String> {
    let FrameDraw {
        image,
        view,
        background,
        text,
        layout,
        push,
        instances,
        extent,
        background_color,
        draw_background,
        final_layout,
        readback,
        timestamps,
        damage,
        old_layout,
    } = draw;
    unsafe { device.reset_command_buffer(frame.command, vk::CommandBufferResetFlags::empty()) }
        .map_err(vk_error("reset frame command buffer"))?;
    let begin = vk::CommandBufferBeginInfo::default();
    unsafe { device.begin_command_buffer(frame.command, &begin) }
        .map_err(vk_error("begin frame command buffer"))?;
    if let Some((timestamps, slot)) = timestamps {
        // The frame fence retired this slot before recording.
        timestamps.reset(device, *slot);
        timestamps.write_frame_begin(device, frame.command, *slot);
    }
    let range = vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1);
    let to_color = [vk::ImageMemoryBarrier2::default()
        // The acquire semaphore is waited at COLOR_ATTACHMENT_OUTPUT, so the
        // layout transition must be ordered after that stage or it can run
        // before the presentation engine has released the image.
        .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
        .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
        // `LOAD` reads the previous attachment contents, so the barrier must
        // make them visible for reading, not only for writing.
        .dst_access_mask(
            vk::AccessFlags2::COLOR_ATTACHMENT_WRITE | vk::AccessFlags2::COLOR_ATTACHMENT_READ,
        )
        .old_layout(*old_layout)
        .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .image(*image)
        .subresource_range(range)];
    let dep = vk::DependencyInfo::default().image_memory_barriers(&to_color);
    unsafe { device.cmd_pipeline_barrier2(frame.command, &dep) };
    let color = [vk::RenderingAttachmentInfo::default()
        .image_view(*view)
        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .load_op(if damage.is_some() {
            vk::AttachmentLoadOp::LOAD
        } else {
            vk::AttachmentLoadOp::CLEAR
        })
        .store_op(vk::AttachmentStoreOp::STORE)
        .clear_value(vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [
                    (*background_color & 255) as f32 / 255.0,
                    ((*background_color >> 8) & 255) as f32 / 255.0,
                    ((*background_color >> 16) & 255) as f32 / 255.0,
                    1.0,
                ],
            },
        })];
    let rendering = vk::RenderingInfo::default()
        .render_area(vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: *extent,
        })
        .layer_count(1)
        .color_attachments(&color);
    if let Some((timestamps, slot)) = timestamps {
        timestamps.write_render_begin(device, frame.command, *slot);
    }
    unsafe {
        device.cmd_begin_rendering(frame.command, &rendering);
        if let Some(bands) = damage {
            // LOAD preserves the rest of the target, but a glyph blended over
            // its own previous pixels would accumulate alpha. Repaint each
            // damaged band from the background first; the clears are
            // scissored, unlike a LOAD_OP_CLEAR attachment clear.
            let attachment = [vk::ClearAttachment::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .color_attachment(0)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [
                            (*background_color & 255) as f32 / 255.0,
                            ((*background_color >> 8) & 255) as f32 / 255.0,
                            ((*background_color >> 16) & 255) as f32 / 255.0,
                            1.0,
                        ],
                    },
                })];
            for band in bands {
                let rects = [vk::ClearRect::default()
                    .rect(band.rect)
                    .base_array_layer(0)
                    .layer_count(1)];
                device.cmd_clear_attachments(frame.command, &attachment, &rects);
            }
        }
        device.cmd_set_viewport(
            frame.command,
            0,
            &[vk::Viewport {
                x: push.padding_x as f32,
                y: push.padding_y as f32,
                width: push.cols as f32 * push.cell_width,
                height: push.rows as f32 * push.cell_height,
                min_depth: 0.0,
                max_depth: 1.0,
            }],
        );
        device.cmd_bind_descriptor_sets(
            frame.command,
            vk::PipelineBindPoint::GRAPHICS,
            *layout,
            0,
            &[frame.descriptors],
            &[],
        );
        device.cmd_push_constants(
            frame.command,
            *layout,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
            0,
            bytemuck::bytes_of(push),
        );
        match damage {
            None => {
                device.cmd_set_scissor(
                    frame.command,
                    0,
                    &[vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent: *extent,
                    }],
                );
                if draw_background.is_some() {
                    device.cmd_bind_pipeline(
                        frame.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        *background,
                    );
                    // Dense shading draws one quad per cell (flat attributes);
                    // sparse shading draws one quad per visible cell. Both use
                    // the full instance count: the vertex shader degenerates
                    // invisible sparse quads so they cost no fragments.
                    device.cmd_draw(frame.command, 4, *instances, 0, 0);
                }
                device.cmd_bind_pipeline(frame.command, vk::PipelineBindPoint::GRAPHICS, *text);
                device.cmd_draw(frame.command, 4, *instances, 0, 0);
            }
            Some(bands) => {
                // One scissored draw per band, restricted to the band's own
                // instances: `gl_InstanceIndex` includes `first_instance`,
                // so the vertex stage also skips the undamaged rows instead
                // of processing every cell and clipping at the rasterizer.
                for band in bands {
                    device.cmd_set_scissor(frame.command, 0, &[band.rect]);
                    if draw_background.is_some() {
                        device.cmd_bind_pipeline(
                            frame.command,
                            vk::PipelineBindPoint::GRAPHICS,
                            *background,
                        );
                        device.cmd_draw(frame.command, 4, band.instances, 0, band.first_instance);
                    }
                    device.cmd_bind_pipeline(frame.command, vk::PipelineBindPoint::GRAPHICS, *text);
                    device.cmd_draw(frame.command, 4, band.instances, 0, band.first_instance);
                }
            }
        }
        device.cmd_end_rendering(frame.command);
    }
    if let Some((timestamps, slot)) = timestamps {
        timestamps.write_render_end(device, frame.command, *slot);
    }
    unsafe {
        let to_final = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
            .dst_stage_mask(if readback.is_some() {
                vk::PipelineStageFlags2::COPY
            } else {
                vk::PipelineStageFlags2::NONE
            })
            .dst_access_mask(if readback.is_some() {
                vk::AccessFlags2::TRANSFER_READ
            } else {
                vk::AccessFlags2::NONE
            })
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(*final_layout)
            .image(*image)
            .subresource_range(range)];
        let dep = vk::DependencyInfo::default().image_memory_barriers(&to_final);
        device.cmd_pipeline_barrier2(frame.command, &dep);
        if let Some(buffer) = readback {
            device.cmd_copy_image_to_buffer(
                frame.command,
                *image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                *buffer,
                &[vk::BufferImageCopy::default()
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: extent.width,
                        height: extent.height,
                        depth: 1,
                    })],
            );
            let host_ready = [vk::BufferMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COPY)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::HOST_READ)
                .buffer(*buffer)
                .offset(0)
                .size(vk::WHOLE_SIZE)];
            let dep = vk::DependencyInfo::default().buffer_memory_barriers(&host_ready);
            device.cmd_pipeline_barrier2(frame.command, &dep);
        }
    }
    if let Some((timestamps, slot)) = timestamps {
        timestamps.write_frame_end(device, frame.command, *slot);
    }
    unsafe { device.end_command_buffer(frame.command) }
        .map_err(vk_error("end frame command buffer"))?;
    Ok(())
}

/// Resolves one `izar_core` colour word into the shader's packed channel
/// order. Tag-less words are treated as a raw 16-slot index for backwards
/// compatibility with the historical encoding.
///
/// The 232-256 xterm cube and greyscale ramp are computed, not tabled, so the
/// palette only has to carry the theme-dependent entries.
fn color(palette: &Palette, value: u32, foreground: bool) -> u32 {
    if value == DEFAULT_COLOR {
        return pack_rgb(if foreground {
            palette.foreground
        } else {
            palette.background
        });
    }
    if value & 0xff00_0000 == RGB_COLOR_TAG {
        return pack_rgb(value & 0x00ff_ffff);
    }
    let index = if value & 0xff00_0000 == INDEXED_COLOR_TAG {
        (value & 0xff) as u8
    } else {
        value.min(15) as u8
    };
    let rgb = if index < 16 {
        palette.ansi[index as usize]
    } else if index < 232 {
        let n = index - 16;
        let cube = |v: u8| if v == 0 { 0 } else { 55 + 40 * v as u32 };
        cube(n / 36) << 16 | cube(n / 6 % 6) << 8 | cube(n % 6)
    } else {
        let grey = 8 + (index as u32 - 232) * 10;
        grey << 16 | grey << 8 | grey
    };
    pack_rgb(rgb)
}

/// A harness switch for real-WSI equivalence testing: `0` always repaints in
/// full, which must be pixel-identical to the damage path. `IZAR_DAMAGE` is
/// the current name; `AURA_DAMAGE` is the pre-rename one. Read once per
/// renderer so the frame path pays no environment lookup.
fn damage_disabled_from_env() -> bool {
    let setting = |name: &str| std::env::var_os(name);
    setting("IZAR_DAMAGE")
        .or_else(|| setting("AURA_DAMAGE"))
        .is_some_and(|value| value == "0")
}

fn pack_rgb(rgb: u32) -> u32 {
    ((rgb >> 16) & 0xff) | (rgb & 0x00ff00) | ((rgb & 0xff) << 16)
}

fn vk_error(context: &'static str) -> impl FnOnce(vk::Result) -> String {
    move |error| format!("{context}: {error:?}")
}

/// Rows whose cell data must be rebuilt from terminal state this frame.
///
/// The terminal reports only rows that *changed* since the previous frame. The
/// renderer, however, drops its own cell cache (`gpu_cells`) and glyph table
/// whenever `invalidate_font()` runs, and `invalidate_font()` marks the grid
/// stale by clearing `grid_size`. In that situation the changed-row set can be
/// empty even though every cached cell was just cleared, which would draw a
/// blank grid for the rest of the process. So a stale cache forces a full
/// rebuild from the viewport instead of relying on the changed-row set.
/// Coalesces sorted dirty rows into disjoint bands of consecutive rows, so
/// the damage journal records each changed span instead of one bounding band.
fn damage_bands(rows: &[usize]) -> Vec<DamageRows> {
    let mut bands: Vec<DamageRows> = Vec::new();
    for &row in rows {
        let row = row as u32;
        match bands.last_mut() {
            Some(last) if last.end == row => last.end = row + 1,
            _ => bands.push(DamageRows::new(row, row + 1)),
        }
    }
    bands
}

pub(crate) fn rows_to_rebuild(height: usize, dirty: Vec<usize>, cache_invalid: bool) -> Vec<usize> {
    if cache_invalid {
        (0..height).collect()
    } else {
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted_cells(cells: &[GpuCell], background: u32) -> usize {
        cells
            .iter()
            .filter(|cell| static_background_painted(cell, background))
            .count()
    }

    #[test]
    fn surface_cursor_blinks_only_when_visible_and_focused() {
        let mut term = Terminal::new(5, 2).unwrap();
        let phases = |term: &Terminal, focused| {
            [false, true].map(|phase| surface_cursor_visible(term, focused, phase))
        };
        assert_eq!(phases(&term, true), [false, true]);
        assert_eq!(phases(&term, false), [true, true]);
        term.process(b"\x1b[2 q");
        assert_eq!(phases(&term, true), [true, true]);
        term.process(b"\x1b[?25l");
        assert_eq!(phases(&term, false), [false, false]);
        term.process(b"\x1b[?25h\x1b[1 q\r\n\r\n");
        term.page_up();
        assert!(term.viewport_offset() > 0);
        assert_eq!(phases(&term, true), [false, false]);
    }

    #[test]
    fn cached_background_coverage_matches_full_scan_after_row_updates() {
        const WIDTH: usize = 37;
        const HEIGHT: usize = 13;
        const BACKGROUND: u32 = 0x181818;
        let mut cells = vec![
            GpuCell {
                glyph: u32::MAX,
                fg: 0xd8d8d8,
                bg: BACKGROUND,
                flags: 0,
                underline_color: u32::MAX,
            };
            WIDTH * HEIGHT
        ];
        let mut coverage = BackgroundCoverage::default();
        coverage.reset(HEIGHT);
        let mut seed = 0x4181_6139_u64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        for iteration in 0..1_200 {
            if iteration == 600 {
                // Simulate a font/palette/grid invalidation, rebuilding every row.
                coverage.reset(HEIGHT);
                cells.fill(GpuCell {
                    glyph: u32::MAX,
                    fg: 0xd8d8d8,
                    bg: BACKGROUND,
                    flags: 0,
                    underline_color: u32::MAX,
                });
                for row in 0..HEIGHT {
                    coverage.update_row(
                        row,
                        painted_cells(&cells[row * WIDTH..(row + 1) * WIDTH], BACKGROUND),
                    );
                }
            }
            let row = random() as usize % HEIGHT;
            for cell in &mut cells[row * WIDTH..(row + 1) * WIDTH] {
                let choice = random() % 16;
                cell.fg = if choice == 1 { BACKGROUND } else { 0xd8d8d8 };
                cell.bg = if choice < 3 { 0x124578 } else { BACKGROUND };
                cell.flags = match choice {
                    4 => CellFlags::INVERSE.bits(),
                    5 => CellFlags::UNDERLINE.bits(),
                    6 => CellFlags::STRIKETHROUGH.bits(),
                    7 => CellFlags::HIDDEN.bits() | CellFlags::UNDERLINE.bits(),
                    _ => 0,
                };
            }
            coverage.update_row(
                row,
                painted_cells(&cells[row * WIDTH..(row + 1) * WIDTH], BACKGROUND),
            );

            for selection_kind in 0..7 {
                let mut push = PushGrid::zeroed();
                push.selection_start = u32::MAX;
                push.selection_end = u32::MAX;
                push.cursor = (random() as usize % cells.len()) as u32;
                push.cursor_visible = (random() % 2) as u32;
                match selection_kind {
                    1 => {
                        push.selection_start = push.cursor;
                        push.selection_end = push.cursor;
                    }
                    2 => {
                        push.selection_start = 0;
                        push.selection_end = (cells.len() - 1) as u32;
                    }
                    3 | 4 => {
                        let first = random() as usize % cells.len();
                        push.selection_start = first as u32;
                        push.selection_end = (first + (random() as usize % 30)) as u32;
                    }
                    5 => {
                        push.selection_start = (cells.len() - 3) as u32;
                        push.selection_end = u32::MAX;
                    }
                    6 => {
                        push.selection_start = 14;
                        push.selection_end = 3;
                    }
                    _ => {}
                }
                assert_eq!(
                    coverage.mode(&cells, &push, BACKGROUND),
                    background_mode(&cells, &push, BACKGROUND),
                    "iteration={iteration}, selection_kind={selection_kind}"
                );
            }
        }
    }

    #[test]
    #[ignore = "manual CPU microbenchmark, not a GPU frame-time measurement"]
    fn background_coverage_cursor_blink_microbenchmark() {
        use std::{hint::black_box, time::Instant};

        for (width, height) in [(120, 40), (240, 60), (400, 100)] {
            let background = 0x181818;
            let cells = vec![
                GpuCell {
                    glyph: 0,
                    fg: 0xd8d8d8,
                    bg: background,
                    flags: 0,
                    underline_color: u32::MAX,
                };
                width * height
            ];
            let mut coverage = BackgroundCoverage::default();
            coverage.reset(height);
            for row in 0..height {
                coverage.update_row(
                    row,
                    painted_cells(&cells[row * width..(row + 1) * width], background),
                );
            }
            let mut push = PushGrid::zeroed();
            push.selection_start = u32::MAX;
            push.selection_end = u32::MAX;
            push.cursor_visible = 1;
            push.cursor = (width * height / 2) as u32;
            const ITERATIONS: usize = 20_000;
            let start = Instant::now();
            for _ in 0..ITERATIONS {
                black_box(background_mode(
                    black_box(&cells),
                    black_box(&push),
                    background,
                ));
            }
            let full_scan = start.elapsed();
            let start = Instant::now();
            for _ in 0..ITERATIONS {
                black_box(coverage.mode(black_box(&cells), black_box(&push), background));
            }
            let cached = start.elapsed();
            println!(
                "background mode {width}x{height}: full={:.1} ns/call cached={:.1} ns/call",
                full_scan.as_nanos() as f64 / ITERATIONS as f64,
                cached.as_nanos() as f64 / ITERATIONS as f64
            );
        }
    }

    #[test]
    fn gpu_cell_matches_five_word_storage_layout() {
        assert_eq!(size_of::<GpuCell>(), 20);
        assert_eq!(std::mem::offset_of!(GpuCell, glyph), 0);
        assert_eq!(std::mem::offset_of!(GpuCell, fg), 4);
        assert_eq!(std::mem::offset_of!(GpuCell, bg), 8);
        assert_eq!(std::mem::offset_of!(GpuCell, flags), 12);
        assert_eq!(std::mem::offset_of!(GpuCell, underline_color), 16);
        assert_eq!(size_of::<GpuGlyph>(), 48);
        assert_eq!(std::mem::offset_of!(GpuGlyph, uv), 0);
        assert_eq!(std::mem::offset_of!(GpuGlyph, size_bearing), 16);
        assert_eq!(std::mem::offset_of!(GpuGlyph, bearing_advance), 32);
        assert_eq!(size_of::<PushGrid>(), 72);
        assert_eq!(std::mem::offset_of!(PushGrid, cols), 0);
        assert_eq!(std::mem::offset_of!(PushGrid, rows), 4);
        assert_eq!(std::mem::offset_of!(PushGrid, cell_width), 8);
        assert_eq!(std::mem::offset_of!(PushGrid, cell_height), 12);
        assert_eq!(std::mem::offset_of!(PushGrid, ascent), 16);
        assert_eq!(std::mem::offset_of!(PushGrid, offset_x), 20);
        assert_eq!(std::mem::offset_of!(PushGrid, offset_y), 24);
        assert_eq!(std::mem::offset_of!(PushGrid, cursor), 28);
        assert_eq!(std::mem::offset_of!(PushGrid, cursor_visible), 32);
        assert_eq!(std::mem::offset_of!(PushGrid, selection_start), 36);
        assert_eq!(std::mem::offset_of!(PushGrid, selection_end), 40);
        assert_eq!(std::mem::offset_of!(PushGrid, cursor_style), 44);
        assert_eq!(std::mem::offset_of!(PushGrid, selection_color), 48);
        assert_eq!(std::mem::offset_of!(PushGrid, padding_x), 52);
        assert_eq!(std::mem::offset_of!(PushGrid, padding_y), 56);
        assert_eq!(std::mem::offset_of!(PushGrid, cursor_color), 60);
        assert_eq!(std::mem::offset_of!(PushGrid, background_color), 64);
        assert_eq!(std::mem::offset_of!(PushGrid, background_dense), 68);
    }

    #[test]
    fn decoration_geometry_matches_shader_formulas() {
        // One decoration row per 16 cell rows, at least one; underline sits on
        // the cell bottom edge inside the descent zone.
        assert_eq!(underline_rows(1), (0, 1));
        assert_eq!(underline_rows(12), (11, 12));
        assert_eq!(underline_rows(20), (19, 20));
        assert_eq!(underline_rows(32), (30, 32));
        // Strikethrough stays centered on the cell.
        assert_eq!(strikethrough_rows(1), (0, 1));
        assert_eq!(strikethrough_rows(12), (6, 7));
        assert_eq!(strikethrough_rows(20), (10, 11));
        assert_eq!(strikethrough_rows(32), (15, 17));
        // Thin cursors are twice the decoration thickness, at least two pixels.
        assert_eq!(cursor_span(1), 2);
        assert_eq!(cursor_span(9), 2);
        assert_eq!(cursor_span(20), 2);
        assert_eq!(cursor_span(48), 6);
        // Cursor styles map to the documented push-constant encoding.
        assert_eq!(push_cursor_style(izar_core::CursorStyle::Block), 0);
        assert_eq!(push_cursor_style(izar_core::CursorStyle::Underline), 1);
        assert_eq!(push_cursor_style(izar_core::CursorStyle::Bar), 2);
    }

    #[test]
    fn ansi_color_words_convert_to_shader_channel_order() {
        assert_eq!(
            color(&Palette::DARK, RGB_COLOR_TAG | 0x123456, true),
            0x563412
        );
        assert_eq!(color(&Palette::DARK, INDEXED_COLOR_TAG | 1, true), 0x0000cd);
        assert_eq!(
            color(&Palette::DARK, INDEXED_COLOR_TAG | 196, true),
            0x0000ff
        );
        assert_eq!(color(&Palette::DARK, DEFAULT_COLOR, false), 0x181818);
    }

    #[test]
    fn a_zero_timeout_vulkan_wait_only_retries_when_nothing_is_ready() {
        assert!(would_block(vk::Result::TIMEOUT));
        assert!(would_block(vk::Result::NOT_READY));
        assert!(!would_block(vk::Result::SUCCESS));
        assert!(!would_block(vk::Result::ERROR_OUT_OF_DATE_KHR));
        assert!(!would_block(vk::Result::ERROR_SURFACE_LOST_KHR));
        assert!(!would_block(vk::Result::ERROR_DEVICE_LOST));
    }

    fn test_params(extent: (u32, u32), images: u32) -> SurfaceParameters {
        SurfaceParameters {
            extent: vk::Extent2D {
                width: extent.0,
                height: extent.1,
            },
            format: vk::Format::B8G8R8A8_UNORM,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
            image_count: images,
            pre_transform: vk::SurfaceTransformFlagsKHR::IDENTITY,
            present_mode: vk::PresentModeKHR::FIFO,
        }
    }

    #[test]
    fn identical_surface_parameters_reuse_the_live_swapchain() {
        // A redundant ConfigureNotify must not destroy and recreate the very
        // swapchain it already owns; this is the point of the check.
        let params = test_params((900, 680), 4);
        assert!(
            swapchain_can_be_reused(
                &params,
                vk::Extent2D {
                    width: 900,
                    height: 680
                },
                vk::Format::B8G8R8A8_UNORM,
                4,
            ),
            "same extent, format, and image count must reuse the swapchain"
        );
    }

    #[test]
    fn every_changing_surface_parameter_forces_a_recreation() {
        let params = test_params((900, 680), 4);
        let extent = vk::Extent2D {
            width: 900,
            height: 680,
        };
        // Extent change in either axis.
        assert!(!swapchain_can_be_reused(
            &params,
            vk::Extent2D {
                width: 901,
                height: 680
            },
            params.format,
            4
        ));
        assert!(!swapchain_can_be_reused(
            &params,
            vk::Extent2D {
                width: 900,
                height: 681
            },
            params.format,
            4
        ));
        // Format change, which also drives pipeline recreation.
        assert!(!swapchain_can_be_reused(
            &params,
            extent,
            vk::Format::R8G8B8A8_UNORM,
            4
        ));
        // The driver may hand out a different image count, which has to be
        // matched by `present_ready` or present indexes out of bounds.
        assert!(!swapchain_can_be_reused(&params, extent, params.format, 3));
        assert!(!swapchain_can_be_reused(&params, extent, params.format, 5));
    }

    #[test]
    fn zero_area_surfaces_never_reuse_or_recreate() {
        // A surface with no area cannot back a swapchain, so the live one is
        // kept until geometry returns. Counting it as "different" would make
        // the renderer try to create an invalid swapchain.
        for (w, h) in [(0, 680), (900, 0), (0, 0)] {
            let params = test_params((w, h), 4);
            assert!(
                !swapchain_can_be_reused(&params, params.extent, params.format, 4),
                "{w}x{h} is not a usable swapchain extent"
            );
        }
    }

    #[test]
    fn redundant_configure_notice_sequence_makes_no_progress() {
        // The observed transition: several ConfigureNotify carrying the same
        // geometry, then a real change, then the same geometry again. Only the
        // steps where a surface parameter actually differs may recreate.
        let steps = [
            ((900u32, 680u32), 4u32),
            ((900, 680), 4),
            ((900, 680), 4),
            ((700, 500), 4),
            ((700, 500), 4),
            ((700, 500), 4),
            ((900, 680), 4),
        ];
        let (mut live_extent, mut live_images) = (
            vk::Extent2D {
                width: 0,
                height: 0,
            },
            0usize,
        );
        let mut recreations = 0;
        for &((w, h), images) in &steps {
            let params = test_params((w, h), images);
            if !swapchain_can_be_reused(
                &params,
                live_extent,
                vk::Format::B8G8R8A8_UNORM,
                live_images,
            ) && params.extent.width != 0
                && params.extent.height != 0
            {
                recreations += 1;
                live_extent = params.extent;
                live_images = params.image_count as usize;
            }
        }
        // 7 events, 3 distinct geometries -> exactly 3 recreations.
        assert_eq!(recreations, 3, "only real geometry changes may recreate");
    }

    #[test]
    fn stale_cached_extent_still_recreates_when_the_surface_moved() {
        // A ConfigureNotify can arrive whose requested size equals the live one
        // while the surface has already moved on; the cached extent is stale, so
        // the reuse check must reject it and rebuild.
        let params = test_params((700, 500), 4);
        assert!(
            !swapchain_can_be_reused(
                &params,
                vk::Extent2D {
                    width: 1133,
                    height: 1024
                },
                params.format,
                4,
            ),
            "a stale cached extent must not be reused"
        );
    }

    #[test]
    fn fresh_cell_cache_rebuilds_every_row() {
        // `invalidate_font()` clears `gpu_cells`, so a terminal with nothing
        // new to report must still repaint. Otherwise the frame after a font
        // change draws an empty grid and the content never comes back.
        assert_eq!(
            rows_to_rebuild(4, vec![], true),
            (0..4).collect::<Vec<_>>(),
            "a stale cache must rebuild the whole grid even with no dirty rows"
        );
        assert_eq!(
            rows_to_rebuild(1, vec![], true),
            vec![0],
            "single-row grids are rebuilt too"
        );
        assert_eq!(
            rows_to_rebuild(4, vec![1, 3], true),
            (0..4).collect::<Vec<_>>(),
            "dirty rows are subsumed by the full rebuild"
        );
        assert_eq!(
            rows_to_rebuild(0, vec![], true),
            Vec::<usize>::new(),
            "empty grids stay empty"
        );
    }

    #[test]
    fn intact_cell_cache_only_rebuilds_dirty_rows() {
        // Guards the hot path: an unchanged cache must not degrade into a
        // full-grid rebuild on every frame.
        assert_eq!(rows_to_rebuild(4, vec![1], false), vec![1]);
        assert_eq!(rows_to_rebuild(4, vec![], false), Vec::<usize>::new());
        assert_eq!(rows_to_rebuild(4, vec![0, 2], false), vec![0, 2]);
    }

    #[test]
    fn atlas_invalidation_resets_upload_flags() {
        // OffscreenRenderer::invalidate_atlas marks the atlas as needing a
        // full re-upload; the next render call must re-upload instead of
        // reusing stale GPU memory.
        if let Ok(mut renderer) = OffscreenRenderer::new(64, 64) {
            renderer.invalidate_atlas();
            assert!(!renderer.atlas_uploaded);
            assert!(!renderer.color_uploaded);
        }
    }

    #[test]
    fn damage_redraw_matches_full_redraw() {
        // The reference renderer clears first: a partial redraw must be equal
        // only when every changed row lies inside the damaged band.
        let Ok(mut font) = Font::load(None, 18.0) else {
            return;
        };
        let metrics = font.metrics();
        let (cols, rows) = (20usize, 6usize);
        let (width, height) = (metrics.width * cols as u32, metrics.height * rows as u32);
        let Ok(mut renderer) = OffscreenRenderer::new(width, height) else {
            return;
        };
        let mut terminal = Terminal::new(cols, rows).unwrap();
        terminal.process(b"\x1b[?25l");
        for row in 1..=rows {
            terminal.process(format!("\x1b[{row};1H{}", "A".repeat(cols)).as_bytes());
        }
        renderer.render(&mut terminal, &mut font).unwrap();
        // Repaint one row after a change that only affects that row.
        terminal.process(b"\x1b[3;5H\x1b[41mB");
        renderer.set_damage(Some((0, 2 * metrics.height, width, metrics.height)));
        let damaged = renderer.render(&mut terminal, &mut font).unwrap();
        let mut reference = OffscreenRenderer::new(width, height).unwrap();
        let full = reference.render(&mut terminal, &mut font).unwrap();
        assert_eq!(damaged, full, "a damaged redraw must equal a full redraw");
    }

    fn timestamps(valid_bits: u32, period_ns: f64) -> GpuTimestamps {
        GpuTimestamps {
            pool: vk::QueryPool::null(),
            valid_mask: if valid_bits >= 64 {
                u64::MAX
            } else {
                (1u64 << valid_bits) - 1
            },
            period_ns,
            results: [GpuFrameTimings::default(); FRAMES],
            submitted: [const { std::cell::Cell::new(false) }; FRAMES],
        }
    }

    #[test]
    fn timestamp_ticks_convert_to_nanoseconds() {
        let ticks = timestamps(64, 1.0);
        assert_eq!(ticks.span(1_000, 2_500), 1_500.0);
        // timestampPeriod is nanoseconds per tick, not a frequency.
        let scaled = timestamps(64, 2.5);
        assert_eq!(scaled.span(100, 140), 100.0);
    }

    #[test]
    fn timestamp_wraparound_respects_valid_bits() {
        let narrow = timestamps(32, 1.0);
        assert_eq!(narrow.span(0xffff_fff0, 0x10), 32.0);
        let full = timestamps(64, 1.0);
        assert_eq!(full.span(u64::MAX - 9, 5), 15.0);
    }
}
