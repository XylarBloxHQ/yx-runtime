#![allow(non_snake_case, non_camel_case_types, clippy::too_many_arguments)]

use std::ffi::{c_char, CString};

use crate::library::{library, symbol};

pub type Handle = u64;

macro_rules! chained {
    ($($n:ident = $t:literal { $($f:ident: $ty:ty),* $(,)? })*) => {
        $(
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub struct $n { pub s: i32, pub next: usize, $(pub $f: $ty),* }

            impl Default for $n {
                fn default() -> Self {
                    let mut v: Self = unsafe { std::mem::zeroed() };
                    v.s = $t;
                    v
                }
            }
        )*

        #[cfg(test)]
        fn chained_sizes() -> Vec<(&'static str, usize, i32)> {
            vec![$((stringify!($n), std::mem::size_of::<$n>(), $t)),*]
        }
    };
}

macro_rules! plain {
    ($($n:ident { $($f:ident: $ty:ty),* $(,)? })*) => {
        $(
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub struct $n { $(pub $f: $ty),* }

            impl Default for $n { fn default() -> Self { unsafe { std::mem::zeroed() } } }
        )*

        #[cfg(test)]
        fn plain_sizes() -> Vec<(&'static str, usize, i32)> {
            vec![$((stringify!($n), std::mem::size_of::<$n>(), -1)),*]
        }
    };
}

plain! {
    Extent2D { w: u32, h: u32 }
    Extent3D { w: u32, h: u32, d: u32 }
    Offset3D { x: i32, y: i32, z: i32 }
    Rect2D { x: i32, y: i32, w: u32, h: u32 }
    Viewport { x: f32, y: f32, w: f32, h: f32, near: f32, far: f32 }
    ImageSubresourceRange { aspect: u32, level: u32, levels: u32, layer: u32, layers: u32 }
    ImageSubresourceLayers { aspect: u32, level: u32, layer: u32, layers: u32 }
    BufferCopy { src: u64, dst: u64, size: u64 }
    BufferImageCopy {
        offset: u64, row: u32, height: u32, sub: ImageSubresourceLayers, at: Offset3D,
        extent: Extent3D
    }
    ImageCopy {
        src: ImageSubresourceLayers, from: Offset3D, dst: ImageSubresourceLayers, to: Offset3D,
        extent: Extent3D
    }
    ImageBlit {
        src: ImageSubresourceLayers, from: [Offset3D; 2], dst: ImageSubresourceLayers,
        to: [Offset3D; 2]
    }
    MemoryRequirements { size: u64, align: u64, types: u32 }
    MemoryType { flags: u32, heap: u32 }
    MemoryHeap { size: u64, flags: u32 }
    PhysicalDeviceMemoryProperties {
        type_count: u32, types: [MemoryType; 32], heap_count: u32, heaps: [MemoryHeap; 16]
    }
    ExtensionProperties { name: [u8; 256], version: u32 }
    SpecializationMapEntry { id: u32, offset: u32, size: usize }
    SpecializationInfo {
        count: u32, entries: *const SpecializationMapEntry, size: usize, data: *const u32
    }
    VertexInputBindingDescription { binding: u32, stride: u32, rate: u32 }
    VertexInputAttributeDescription { location: u32, binding: u32, format: i32, offset: u32 }
    VertexInputBindingDivisorDescription { binding: u32, divisor: u32 }
    PipelineColorBlendAttachmentState {
        enable: u32, src: u32, dst: u32, op: u32, src_a: u32, dst_a: u32, op_a: u32, mask: u32
    }
    StencilOpState {
        fail: u32, pass: u32, zfail: u32, cmp: u32, read: u32, write: u32, reference: u32
    }
    PhysicalDeviceLimits {
        dim_1d: u32, dim_2d: u32, dim_3d: u32, dim_cube: u32, layers: u32, a: [u32; 2],
        storage_range: u32, push: u32, allocs: u32, samplers: u32, granularity: u64, sparse: u64,
        b: [u32; 38], shared: u32, groups: [u32; 3], invocations: u32, group_size: [u32; 3],
        d: [u32; 5], lod_bias: f32, anisotropy: f32, viewports: u32, viewport_dim: [u32; 2],
        viewport_range: [f32; 2], e: u32, map_align: usize, texel_align: u64, uniform_align: u64,
        storage_align: u64, f: [u32; 7], fb: [u32; 3], color_samples: u32, depth_samples: u32,
        stencil_samples: u32, none_samples: u32, attachments: u32, g: [u32; 6], timestamps: u32,
        timestamp_period: f32, i: [u32; 4], point: [f32; 2], line: [f32; 2], j: [f32; 2],
        k: [u32; 2], copy_align: u64, row_align: u64, atom: u64
    }
    PhysicalDeviceProperties {
        api: u32, driver: u32, vendor: u32, device: u32, kind: u32, name: [u8; 256], uuid: [u8; 16],
        limits: PhysicalDeviceLimits, sparse: [u32; 5]
    }
    SurfaceCapabilitiesKHR {
        min_images: u32, max_images: u32, extent: Extent2D, min_extent: Extent2D,
        max_extent: Extent2D, layers: u32, transforms: u32, transform: u32, alpha: u32, usage: u32
    }
    SurfaceFormatKHR { format: i32, space: i32 }
    DescriptorSetLayoutBinding { binding: u32, kind: u32, count: u32, stages: u32, samplers: usize }
    DescriptorPoolSize { kind: u32, count: u32 }
    DescriptorImageInfo { sampler: Handle, view: Handle, layout: u32 }
    PushConstantRange { stages: u32, offset: u32, size: u32 }
    HostAddressRangeEXT { at: usize, size: usize }
    DeviceAddressRangeEXT { at: u64, size: u64 }
    PipelineBinaryDataKHR { size: usize, data: usize }
    PipelineBinaryKeysAndDataKHR {
        count: u32, keys: *const PipelineBinaryKeyKHR, data: *const PipelineBinaryDataKHR
    }
}

chained! {
    ApplicationInfo = 0 { name: usize, version: u32, engine: usize, engine_version: u32, api: u32 }
    InstanceCreateInfo = 1 {
        flags: u32, app: *const ApplicationInfo, layer_count: u32, layers: *const usize,
        ext_count: u32, exts: *const usize
    }
    DeviceQueueCreateInfo = 2 { flags: u32, family: u32, count: u32, priorities: *const f32 }
    DeviceCreateInfo = 3 {
        flags: u32, queue_count: u32, queues: *const DeviceQueueCreateInfo, layer_count: u32,
        layers: usize, ext_count: u32, exts: *const usize, features: usize
    }
    MemoryAllocateInfo = 5 { size: u64, kind: u32 }
    MemoryAllocateFlagsInfo = 1000060000 { flags: u32, mask: u32 }
    MemoryDedicatedAllocateInfo = 1000127001 { image: Handle, buffer: Handle }
    BufferCreateInfo = 12 {
        flags: u32, size: u64, usage: u32, sharing: u32, family_count: u32, families: usize
    }
    BufferDeviceAddressInfo = 1000244001 { buffer: Handle }
    ImageCreateInfo = 14 {
        flags: u32, kind: u32, format: i32, extent: Extent3D, levels: u32, layers: u32,
        samples: u32, tiling: u32, usage: u32, sharing: u32, family_count: u32, families: usize,
        layout: u32
    }
    ImageViewCreateInfo = 15 {
        flags: u32, image: Handle, kind: u32, format: i32, swizzle: [u32; 4],
        range: ImageSubresourceRange
    }
    ImageViewUsageCreateInfo = 1000117002 { usage: u32 }
    SamplerCreateInfo = 31 {
        flags: u32, mag: u32, min: u32, mip: u32, u: u32, v: u32, w: u32, bias: f32, aniso: u32,
        max_aniso: f32, compare: u32, op: u32, min_lod: f32, max_lod: f32, border: u32,
        unnormalized: u32
    }
    BufferViewCreateInfo = 13 { flags: u32, buffer: Handle, format: i32, at: u64, size: u64 }
    PipelineLayoutCreateInfo = 30 {
        flags: u32, set_count: u32, sets: *const Handle, range_count: u32,
        ranges: *const PushConstantRange
    }
    DescriptorSetLayoutCreateInfo = 32 {
        flags: u32, count: u32, bindings: *const DescriptorSetLayoutBinding
    }
    DescriptorSetLayoutBindingFlagsCreateInfo = 1000161000 { count: u32, flags: *const u32 }
    DescriptorPoolCreateInfo = 33 {
        flags: u32, sets: u32, count: u32, sizes: *const DescriptorPoolSize
    }
    DescriptorSetAllocateInfo = 34 { pool: Handle, count: u32, layouts: *const Handle }
    WriteDescriptorSet = 35 {
        set: Handle, binding: u32, at: u32, count: u32, kind: u32, images: *const DescriptorImageInfo,
        buffers: usize, texels: *const Handle
    }
    ShaderModuleCreateInfo = 16 { flags: u32, size: usize, code: *const u32 }
    PipelineShaderStageCreateInfo = 18 {
        flags: u32, stage: u32, module: Handle, name: *const c_char, spec: *const SpecializationInfo
    }
    PipelineVertexInputStateCreateInfo = 19 {
        flags: u32, binding_count: u32, bindings: *const VertexInputBindingDescription,
        attribute_count: u32, attributes: *const VertexInputAttributeDescription
    }
    PipelineVertexInputDivisorStateCreateInfo = 1000190001 {
        count: u32, divisors: *const VertexInputBindingDivisorDescription
    }
    PipelineInputAssemblyStateCreateInfo = 20 { flags: u32, topology: u32, restart: u32 }
    PipelineViewportStateCreateInfo = 22 {
        flags: u32, viewport_count: u32, viewports: usize, scissor_count: u32, scissors: usize
    }
    PipelineRasterizationStateCreateInfo = 23 {
        flags: u32, clamp: u32, discard: u32, polygon: u32, cull: u32, front: u32, bias: u32,
        bias_constant: f32, bias_clamp: f32, bias_slope: f32, line: f32
    }
    PipelineMultisampleStateCreateInfo = 24 {
        flags: u32, samples: u32, shading: u32, min_shading: f32, mask: *const u32,
        alpha_coverage: u32, alpha_one: u32
    }
    PipelineDepthStencilStateCreateInfo = 25 {
        flags: u32, test: u32, write: u32, op: u32, bounds: u32, stencil: u32,
        front: StencilOpState, back: StencilOpState, min: f32, max: f32
    }
    PipelineColorBlendStateCreateInfo = 26 {
        flags: u32, logic: u32, logic_op: u32, count: u32,
        attachments: *const PipelineColorBlendAttachmentState, constants: [f32; 4]
    }
    PipelineDynamicStateCreateInfo = 27 { flags: u32, count: u32, states: *const u32 }
    GraphicsPipelineCreateInfo = 28 {
        flags: u32, stage_count: u32, stages: *const PipelineShaderStageCreateInfo,
        vertex: *const PipelineVertexInputStateCreateInfo,
        assembly: *const PipelineInputAssemblyStateCreateInfo, tess: usize,
        viewport: *const PipelineViewportStateCreateInfo,
        raster: *const PipelineRasterizationStateCreateInfo,
        multisample: *const PipelineMultisampleStateCreateInfo,
        depth: *const PipelineDepthStencilStateCreateInfo,
        blend: *const PipelineColorBlendStateCreateInfo,
        dynamic: *const PipelineDynamicStateCreateInfo, layout: Handle, pass: Handle, subpass: u32, base: Handle,
        base_index: i32
    }
    ComputePipelineCreateInfo = 29 {
        flags: u32, stage: PipelineShaderStageCreateInfo, layout: Handle, base: Handle, base_index: i32
    }
    PipelineRenderingCreateInfo = 1000044002 {
        views: u32, count: u32, colors: *const i32, depth: i32, stencil: i32
    }
    PipelineCreateFlags2CreateInfo = 1000470005 { flags: u64 }
    CommandPoolCreateInfo = 39 { flags: u32, family: u32 }
    CommandBufferAllocateInfo = 40 { pool: Handle, level: u32, count: u32 }
    CommandBufferBeginInfo = 42 { flags: u32, inherit: usize }
    MemoryBarrier2 = 1000314000 { src: u64, src_access: u64, dst: u64, dst_access: u64 }
    ImageMemoryBarrier2 = 1000314002 {
        src: u64, src_access: u64, dst: u64, dst_access: u64, old: u32, new: u32, src_family: u32,
        dst_family: u32, image: Handle, range: ImageSubresourceRange
    }
    DependencyInfo = 1000314003 {
        flags: u32, memory_count: u32, memory: *const MemoryBarrier2, buffer_count: u32,
        buffers: usize, image_count: u32, images: *const ImageMemoryBarrier2
    }
    RenderingAttachmentInfo = 1000044001 {
        view: Handle, layout: u32, resolve_mode: u32, resolve: Handle, resolve_layout: u32, load: u32,
        store: u32, clear: [u32; 4]
    }
    RenderingInfo = 1000044000 {
        flags: u32, area: Rect2D, layers: u32, views: u32, count: u32,
        colors: *const RenderingAttachmentInfo, depth: *const RenderingAttachmentInfo,
        stencil: *const RenderingAttachmentInfo
    }
    SubmitInfo2 = 1000314004 {
        flags: u32, wait_count: u32, waits: *const SemaphoreSubmitInfo, count: u32,
        buffers: *const CommandBufferSubmitInfo, signal_count: u32,
        signals: *const SemaphoreSubmitInfo
    }
    SemaphoreSubmitInfo = 1000314005 { semaphore: Handle, value: u64, stages: u64, device: u32 }
    CommandBufferSubmitInfo = 1000314006 { buffer: usize, mask: u32 }
    SemaphoreCreateInfo = 9 { flags: u32 }
    SemaphoreTypeCreateInfo = 1000207002 { kind: u32, value: u64 }
    SemaphoreWaitInfo = 1000207004 {
        flags: u32, count: u32, semaphores: *const Handle, values: *const u64
    }
    FenceCreateInfo = 8 { flags: u32 }
    QueryPoolCreateInfo = 11 { flags: u32, kind: u32, count: u32, stats: u32 }
    SwapchainCreateInfoKHR = 1000001000 {
        flags: u32, surface: Handle, images: u32, format: i32, space: i32, extent: Extent2D, layers: u32,
        usage: u32, sharing: u32, family_count: u32, families: usize, transform: u32, alpha: u32,
        mode: u32, clipped: u32, old: Handle
    }
    PresentInfoKHR = 1000001001 {
        wait_count: u32, waits: *const Handle, count: u32, chains: *const Handle, images: *const u32,
        results: *mut i32
    }
    WaylandSurfaceCreateInfoKHR = 1000006000 { flags: u32, display: usize, surface: usize }
    XlibSurfaceCreateInfoKHR = 1000004000 { flags: u32, display: usize, window: usize }
    SwapchainPresentFenceInfoKHR = 1000275001 { count: u32, fences: *const Handle }
    PresentId2KHR = 1000479001 { count: u32, ids: *const u64 }
    PresentWait2InfoKHR = 1000480002 { id: u64, timeout: u64 }
    SurfacePresentModeKHR = 1000274000 { mode: u32 }
    PhysicalDeviceSurfaceInfo2KHR = 1000119000 { surface: Handle }
    SurfaceCapabilities2KHR = 1000119001 { caps: SurfaceCapabilitiesKHR }
    SurfaceCapabilitiesPresentId2KHR = 1000479000 { ok: u32 }
    SurfaceCapabilitiesPresentWait2KHR = 1000480000 { ok: u32 }
    FormatProperties2 = 1000059002 { linear: u32, optimal: u32, buffer: u32 }
    PhysicalDeviceFeatures2 = 1000059000 { f: [u32; 55] }
    PhysicalDeviceProperties2 = 1000059001 { p: PhysicalDeviceProperties }
    PhysicalDeviceMemoryProperties2 = 1000059006 { p: PhysicalDeviceMemoryProperties }
    PhysicalDeviceMemoryBudgetPropertiesEXT = 1000237000 { budget: [u64; 16], used: [u64; 16] }
    PhysicalDeviceVulkan11Features = 49 { f: [u32; 12] }
    PhysicalDeviceVulkan12Features = 51 { f: [u32; 47] }
    PhysicalDeviceVulkan13Features = 53 { f: [u32; 15] }
    PhysicalDeviceVulkan14Features = 55 { f: [u32; 21] }
    PhysicalDeviceExtendedDynamicState3FeaturesEXT = 1000455000 { f: [u32; 31] }
    PhysicalDeviceDriverProperties = 1000196000 {
        id: u32, name: [u8; 256], info: [u8; 256], conformance: [u8; 4]
    }
    PhysicalDeviceDescriptorHeapPropertiesEXT = 1000135008 {
        sampler_align: u64, resource_align: u64, max_sampler: u64, max_resource: u64,
        sampler_reserved: u64, sampler_reserved_embedded: u64, resource_reserved: u64,
        sampler_size: u64, image_size: u64, buffer_size: u64, sampler_desc_align: u64,
        image_desc_align: u64, buffer_desc_align: u64, push: u64, capture: usize, embedded: u32,
        ycbcr: u32, sparse: u32, protected: u32
    }
    ImageDescriptorInfoEXT = 1000135001 { view: *const ImageViewCreateInfo, layout: u32 }
    TexelBufferDescriptorInfoEXT = 1000135000 { format: i32, range: DeviceAddressRangeEXT }
    ResourceDescriptorInfoEXT = 1000135002 { kind: u32, data: usize }
    BindHeapInfoEXT = 1000135003 { range: DeviceAddressRangeEXT, reserved: u64, reserved_size: u64 }
    PushDataInfoEXT = 1000135004 { offset: u32, data: HostAddressRangeEXT }
    DescriptorSetAndBindingMappingEXT = 1000135005 {
        set: u32, binding: u32, count: u32, mask: u32, source: u32, data: MappingData
    }
    ShaderDescriptorSetAndBindingMappingInfoEXT = 1000135006 {
        count: u32, mappings: *const DescriptorSetAndBindingMappingEXT
    }
    PipelineBinaryCreateInfoKHR = 1000483001 {
        data: *const PipelineBinaryKeysAndDataKHR, pipeline: Handle, info: usize
    }
    PipelineBinaryInfoKHR = 1000483002 { count: u32, binaries: *const Handle }
    PipelineBinaryKeyKHR = 1000483003 { size: u32, key: [u8; 32] }
    PipelineCreateInfoKHR = 1000483007 { }
    PipelineBinaryDataInfoKHR = 1000483006 { binary: Handle }
    PipelineBinaryHandlesInfoKHR = 1000483009 { count: u32, binaries: *mut Handle }
    ReleaseCapturedPipelineDataInfoKHR = 1000483005 { pipeline: Handle }
    ExternalMemoryBufferCreateInfo = 1000072000 { types: u32 }
    ImportMemoryHostPointerInfoEXT = 1000178000 { kind: u32, at: usize }
    MemoryHostPointerPropertiesEXT = 1000178001 { types: u32 }
    ImageFormatListCreateInfo = 1000147000 { count: u32, formats: *const i32 }
    DebugUtilsMessengerCreateInfoEXT = 1000128004 {
        flags: u32, severity: u32, kind: u32, call: usize, user: usize
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
pub struct MappingData(pub [u32; 14]);

macro_rules! funcs {
    ($($n:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        enum Index { $($n),*, Count }

        const NAMES: &[&str] = &[$(stringify!($n)),*];

        static mut TABLE: [usize; Index::Count as usize] = [0; Index::Count as usize];
        $(
            #[inline(always)]
            pub unsafe fn $n($($a: $t),*) $(-> $r)? {
                std::mem::transmute::<usize, unsafe extern "C" fn($($t),*) $(-> $r)?>(
                    TABLE[Index::$n as usize]
                )($($a),*)
            }
        )*
    };
}

pub(crate) use {chained, funcs, plain};

type Pointer<T> = *const T;
type MutPointer<T> = *mut T;

funcs! {
    CreateInstance(i: Pointer<InstanceCreateInfo>, a: usize, o: MutPointer<usize>) -> i32;
    EnumerateInstanceExtensionProperties(l: usize, n: MutPointer<u32>, o: MutPointer<ExtensionProperties>) -> i32;
    EnumeratePhysicalDevices(i: usize, n: MutPointer<u32>, o: MutPointer<usize>) -> i32;
    GetPhysicalDeviceProperties2(p: usize, o: MutPointer<PhysicalDeviceProperties2>);
    GetPhysicalDeviceFeatures2(p: usize, o: MutPointer<PhysicalDeviceFeatures2>);
    GetPhysicalDeviceMemoryProperties2(p: usize, o: MutPointer<PhysicalDeviceMemoryProperties2>);
    GetPhysicalDeviceFormatProperties2(p: usize, f: i32, o: MutPointer<FormatProperties2>);
    EnumerateDeviceExtensionProperties(
        p: usize, l: usize, n: MutPointer<u32>, o: MutPointer<ExtensionProperties>
    ) -> i32;
    GetMemoryHostPointerPropertiesEXT(
        d: usize, k: u32, a: usize, o: MutPointer<MemoryHostPointerPropertiesEXT>
    ) -> i32;
    CreateDevice(p: usize, i: Pointer<DeviceCreateInfo>, a: usize, o: MutPointer<usize>) -> i32;
    GetDeviceQueue(d: usize, f: u32, i: u32, o: MutPointer<usize>);
    CreateDebugUtilsMessengerEXT(
        i: usize, c: Pointer<DebugUtilsMessengerCreateInfoEXT>, a: usize, o: MutPointer<Handle>
    ) -> i32;
    AllocateMemory(d: usize, i: Pointer<MemoryAllocateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    FreeMemory(d: usize, m: Handle, a: usize);
    MapMemory(d: usize, m: Handle, at: u64, n: u64, f: u32, o: MutPointer<usize>) -> i32;
    CreateBuffer(d: usize, i: Pointer<BufferCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroyBuffer(d: usize, b: Handle, a: usize);
    GetBufferMemoryRequirements(d: usize, b: Handle, o: MutPointer<MemoryRequirements>);
    BindBufferMemory(d: usize, b: Handle, m: Handle, at: u64) -> i32;
    GetBufferDeviceAddress(d: usize, i: Pointer<BufferDeviceAddressInfo>) -> u64;
    CreateImage(d: usize, i: Pointer<ImageCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroyImage(d: usize, i: Handle, a: usize);
    GetImageMemoryRequirements(d: usize, b: Handle, o: MutPointer<MemoryRequirements>);
    BindImageMemory(d: usize, b: Handle, m: Handle, at: u64) -> i32;
    CreateImageView(d: usize, i: Pointer<ImageViewCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroyImageView(d: usize, v: Handle, a: usize);
    CreateBufferView(d: usize, i: Pointer<BufferViewCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroyBufferView(d: usize, v: Handle, a: usize);
    CreateSampler(d: usize, i: Pointer<SamplerCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    CreateDescriptorSetLayout(
        d: usize, i: Pointer<DescriptorSetLayoutCreateInfo>, a: usize, o: MutPointer<Handle>
    ) -> i32;
    CreateDescriptorPool(d: usize, i: Pointer<DescriptorPoolCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    AllocateDescriptorSets(d: usize, i: Pointer<DescriptorSetAllocateInfo>, o: MutPointer<Handle>) -> i32;
    UpdateDescriptorSets(d: usize, n: u32, w: Pointer<WriteDescriptorSet>, k: u32, c: usize);
    CreatePipelineLayout(d: usize, i: Pointer<PipelineLayoutCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    CmdBindDescriptorSets(c: usize, k: u32, l: Handle, first: u32, n: u32, s: Pointer<Handle>, dn: u32, d: Pointer<u32>);
    CmdPushConstants(c: usize, l: Handle, stages: u32, at: u32, n: u32, d: Pointer<u32>);
    CreateGraphicsPipelines(
        d: usize, c: Handle, n: u32, i: Pointer<GraphicsPipelineCreateInfo>, a: usize, o: MutPointer<Handle>
    ) -> i32;
    CreateComputePipelines(
        d: usize, c: Handle, n: u32, i: Pointer<ComputePipelineCreateInfo>, a: usize, o: MutPointer<Handle>
    ) -> i32;
    DestroyPipeline(d: usize, p: Handle, a: usize);
    GetPipelineKeyKHR(d: usize, i: *const PipelineCreateInfoKHR, k: MutPointer<PipelineBinaryKeyKHR>) -> i32;
    CreatePipelineBinariesKHR(
        d: usize, i: Pointer<PipelineBinaryCreateInfoKHR>, a: usize, o: MutPointer<PipelineBinaryHandlesInfoKHR>
    ) -> i32;
    GetPipelineBinaryDataKHR(
        d: usize, i: Pointer<PipelineBinaryDataInfoKHR>, k: MutPointer<PipelineBinaryKeyKHR>, n: MutPointer<usize>, o: usize
    ) -> i32;
    DestroyPipelineBinaryKHR(d: usize, b: Handle, a: usize);
    ReleaseCapturedPipelineDataKHR(
        d: usize, i: Pointer<ReleaseCapturedPipelineDataInfoKHR>, a: usize
    ) -> i32;
    CreateCommandPool(d: usize, i: Pointer<CommandPoolCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    ResetCommandPool(d: usize, p: Handle, f: u32) -> i32;
    AllocateCommandBuffers(d: usize, i: Pointer<CommandBufferAllocateInfo>, o: MutPointer<usize>) -> i32;
    BeginCommandBuffer(c: usize, i: Pointer<CommandBufferBeginInfo>) -> i32;
    EndCommandBuffer(c: usize) -> i32;
    CreateSemaphore(d: usize, i: Pointer<SemaphoreCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroySemaphore(d: usize, s: Handle, a: usize);
    WaitSemaphores(d: usize, i: Pointer<SemaphoreWaitInfo>, t: u64) -> i32;
    GetSemaphoreCounterValue(d: usize, s: Handle, o: MutPointer<u64>) -> i32;
    CreateFence(d: usize, i: Pointer<FenceCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroyFence(d: usize, f: Handle, a: usize);
    WaitForFences(d: usize, n: u32, f: Pointer<Handle>, all: u32, t: u64) -> i32;
    ResetFences(d: usize, n: u32, f: Pointer<Handle>) -> i32;
    CreateQueryPool(d: usize, i: Pointer<QueryPoolCreateInfo>, a: usize, o: MutPointer<Handle>) -> i32;
    ResetQueryPool(d: usize, q: Handle, at: u32, n: u32);
    GetQueryPoolResults(
        d: usize, q: Handle, at: u32, n: u32, size: usize, o: usize, stride: u64, f: u32
    ) -> i32;
    QueueSubmit2(q: usize, n: u32, i: Pointer<SubmitInfo2>, f: Handle) -> i32;
    QueueWaitIdle(q: usize) -> i32;
    QueuePresentKHR(q: usize, i: Pointer<PresentInfoKHR>) -> i32;
    WriteSamplerDescriptorsEXT(
        d: usize, n: u32, s: Pointer<SamplerCreateInfo>, o: Pointer<HostAddressRangeEXT>
    ) -> i32;
    WriteResourceDescriptorsEXT(
        d: usize, n: u32, r: Pointer<ResourceDescriptorInfoEXT>, o: Pointer<HostAddressRangeEXT>
    ) -> i32;
    CmdBindSamplerHeapEXT(c: usize, i: Pointer<BindHeapInfoEXT>);
    CmdBindResourceHeapEXT(c: usize, i: Pointer<BindHeapInfoEXT>);
    CmdPushDataEXT(c: usize, i: Pointer<PushDataInfoEXT>);
    CmdPipelineBarrier2(c: usize, i: Pointer<DependencyInfo>);
    CmdBeginRendering(c: usize, i: Pointer<RenderingInfo>);
    CmdEndRendering(c: usize);
    CmdBindPipeline(c: usize, k: u32, p: Handle);
    CmdBindIndexBuffer(c: usize, b: Handle, at: u64, k: u32);
    CmdBindVertexBuffers(c: usize, first: u32, n: u32, b: Pointer<Handle>, at: Pointer<u64>);
    CmdDraw(c: usize, n: u32, i: u32, v0: u32, i0: u32);
    CmdDrawIndexed(c: usize, n: u32, i: u32, first: u32, base: i32, i0: u32);
    CmdDrawIndirect(c: usize, b: Handle, at: u64, n: u32, stride: u32);
    CmdDrawIndexedIndirect(c: usize, b: Handle, at: u64, n: u32, stride: u32);
    CmdDispatch(c: usize, x: u32, y: u32, z: u32);
    CmdDispatchIndirect(c: usize, b: Handle, at: u64);
    CmdSetViewportWithCount(c: usize, n: u32, v: Pointer<Viewport>);
    CmdSetScissorWithCount(c: usize, n: u32, r: Pointer<Rect2D>);
    CmdSetCullMode(c: usize, m: u32);
    CmdSetFrontFace(c: usize, f: u32);
    CmdSetPrimitiveTopology(c: usize, t: u32);
    CmdSetPrimitiveRestartEnable(c: usize, e: u32);
    CmdSetDepthTestEnable(c: usize, e: u32);
    CmdSetDepthWriteEnable(c: usize, e: u32);
    CmdSetDepthCompareOp(c: usize, o: u32);
    CmdSetStencilTestEnable(c: usize, e: u32);
    CmdSetStencilOp(c: usize, face: u32, fail: u32, pass: u32, zfail: u32, op: u32);
    CmdSetStencilCompareMask(c: usize, face: u32, m: u32);
    CmdSetStencilWriteMask(c: usize, face: u32, m: u32);
    CmdSetStencilReference(c: usize, face: u32, r: u32);
    CmdSetDepthBiasEnable(c: usize, e: u32);
    CmdSetDepthBias(c: usize, k: f32, clamp: f32, slope: f32);
    CmdSetBlendConstants(c: usize, v: Pointer<f32>);
    CmdSetPolygonModeEXT(c: usize, m: u32);
    CmdSetDepthClampEnableEXT(c: usize, e: u32);
    CmdSetDepthClipEnableEXT(c: usize, e: u32);
    CmdCopyBuffer(c: usize, s: Handle, d: Handle, n: u32, r: Pointer<BufferCopy>);
    CmdCopyImage(c: usize, s: Handle, sl: u32, d: Handle, dl: u32, n: u32, r: Pointer<ImageCopy>);
    CmdBlitImage(c: usize, s: Handle, sl: u32, d: Handle, dl: u32, n: u32, r: Pointer<ImageBlit>, f: u32);
    CmdCopyBufferToImage(c: usize, s: Handle, d: Handle, l: u32, n: u32, r: Pointer<BufferImageCopy>);
    CmdCopyImageToBuffer(c: usize, s: Handle, l: u32, d: Handle, n: u32, r: Pointer<BufferImageCopy>);
    CmdFillBuffer(c: usize, b: Handle, at: u64, n: u64, v: u32);
    CmdClearColorImage(c: usize, i: Handle, l: u32, v: Pointer<[u32; 4]>, n: u32, r: Pointer<ImageSubresourceRange>);
    CmdClearDepthStencilImage(
        c: usize, i: Handle, l: u32, v: Pointer<u64>, n: u32, r: Pointer<ImageSubresourceRange>
    );
    CmdBeginQuery(c: usize, q: Handle, i: u32, f: u32);
    CmdEndQuery(c: usize, q: Handle, i: u32);
    CmdWriteTimestamp2(c: usize, s: u64, q: Handle, i: u32);
    CmdCopyQueryPoolResults(c: usize, q: Handle, at: u32, n: u32, b: Handle, off: u64, stride: u64, f: u32);
    CreateWaylandSurfaceKHR(i: usize, c: Pointer<WaylandSurfaceCreateInfoKHR>, a: usize, o: MutPointer<Handle>) -> i32;
    CreateXlibSurfaceKHR(i: usize, c: Pointer<XlibSurfaceCreateInfoKHR>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroySurfaceKHR(i: usize, s: Handle, a: usize);
    GetPhysicalDeviceSurfaceSupportKHR(p: usize, f: u32, s: Handle, o: MutPointer<u32>) -> i32;
    GetPhysicalDeviceSurfaceCapabilities2KHR(
        p: usize, i: Pointer<PhysicalDeviceSurfaceInfo2KHR>, o: MutPointer<SurfaceCapabilities2KHR>
    ) -> i32;
    GetPhysicalDeviceSurfaceFormatsKHR(p: usize, s: Handle, n: MutPointer<u32>, o: MutPointer<SurfaceFormatKHR>) -> i32;
    GetPhysicalDeviceSurfacePresentModesKHR(p: usize, s: Handle, n: MutPointer<u32>, o: MutPointer<u32>) -> i32;
    CreateSwapchainKHR(d: usize, i: Pointer<SwapchainCreateInfoKHR>, a: usize, o: MutPointer<Handle>) -> i32;
    DestroySwapchainKHR(d: usize, s: Handle, a: usize);
    GetSwapchainImagesKHR(d: usize, s: Handle, n: MutPointer<u32>, o: MutPointer<Handle>) -> i32;
    AcquireNextImageKHR(d: usize, s: Handle, t: u64, sem: Handle, f: Handle, o: MutPointer<u32>) -> i32;
    WaitForPresent2KHR(d: usize, s: Handle, i: Pointer<PresentWait2InfoKHR>) -> i32;
}

unsafe fn ask(get: impl Fn(*const c_char) -> usize, name: &str) -> usize {
    let one = |n: String| get(CString::new(n).unwrap().as_ptr());
    let a = one(format!("vk{name}"));
    if a != 0 {
        return a;
    }
    name.strip_suffix("KHR")
        .map_or(0, |n| one(format!("vk{n}EXT")))
}

unsafe fn fill(get: impl Fn(*const c_char) -> usize) {
    for (i, name) in NAMES.iter().enumerate() {
        if TABLE[i] == 0 {
            TABLE[i] = ask(&get, name);
        }
    }
}

type Get = unsafe extern "C" fn(usize, *const c_char) -> usize;

unsafe fn getter() -> Option<Get> {
    let l = library("libvulkan.so.1");
    let f = symbol(l, "vkGetInstanceProcAddr");
    (f != 0).then(|| std::mem::transmute::<usize, Get>(f))
}

pub unsafe fn load() -> bool {
    let Some(g) = getter() else { return false };
    fill(|n| g(0, n));
    TABLE[Index::CreateInstance as usize] != 0
}

pub unsafe fn load_instance(i: usize) {
    let g = getter().unwrap();
    fill(|n| g(i, n));
}

pub unsafe fn load_device(i: usize, d: usize) {
    let g = getter().unwrap();
    let f = g(i, c"vkGetDeviceProcAddr".as_ptr());
    if f == 0 {
        return;
    }
    let f = std::mem::transmute::<usize, Get>(f);
    for (index, name) in NAMES.iter().enumerate() {
        if [
            "Enumerate",
            "GetPhysical",
            "CreateInstance",
            "DestroyInstance",
            "CreateDevice",
            "CreateWayland",
            "CreateXlib",
            "DestroySurface",
            "CreateDebug",
            "DestroyDebug",
        ]
        .iter()
        .any(|p| name.starts_with(p))
        {
            continue;
        }
        let a = ask(|n| f(d, n), name);
        if a != 0 {
            TABLE[index] = a;
        }
    }
}

pub fn has(name: &str) -> bool {
    NAMES
        .iter()
        .position(|m| *m == name)
        .is_some_and(|i| unsafe { TABLE[i] != 0 })
}

#[cfg(test)]
#[test]
fn vulkan_header() {
    let mut c = String::from(
        "#define VK_USE_PLATFORM_WAYLAND_KHR\n#define VK_USE_PLATFORM_XLIB_KHR\n\
         #include <vulkan/vulkan.h>\n",
    );
    for (n, size, kind) in plain_sizes().into_iter().chain(chained_sizes()) {
        c += &format!("_Static_assert(sizeof(Vk{n}) == {size}, \"{n} size\");\n");
        if kind >= 0 {
            let mut e = String::from("VK_STRUCTURE_TYPE");
            let b = n.as_bytes();
            for (i, ch) in n.chars().enumerate() {
                if ch.is_ascii_digit() && i > 0 && !b[i - 1].is_ascii_digit()
                    || ch.is_ascii_uppercase() && (i == 0 || !b[i - 1].is_ascii_uppercase())
                {
                    if !(ch.is_ascii_digit() && n.contains("Vulkan1")) || b[i - 1] == b'n' {
                        e.push('_');
                    }
                }
                e.push(ch.to_ascii_uppercase());
            }
            let e = e
                .replace("VULKAN_11", "VULKAN_1_1")
                .replace("VULKAN_12", "VULKAN_1_2")
                .replace("VULKAN_13", "VULKAN_1_3")
                .replace("VULKAN_14", "VULKAN_1_4");
            c += &format!("_Static_assert({e} == {kind}, \"{n} type\");\n");
        }
    }
    c += "_Static_assert(sizeof(VkDescriptorMappingSourceDataEXT) == 56, \"MappingData\");\n";

    c = c.replacen(
        "#include <vulkan/vulkan.h>\n",
        "#include <vulkan/vulkan.h>\n#include <stddef.h>\n",
        1,
    ) + &format!(
        "_Static_assert(offsetof(VkPhysicalDeviceLimits, framebufferColorSampleCounts) == {} && \
         offsetof(VkPhysicalDeviceLimits, timestampPeriod) == {}, \"limits\");\n",
        std::mem::offset_of!(PhysicalDeviceLimits, color_samples),
        std::mem::offset_of!(PhysicalDeviceLimits, timestamp_period)
    );
    let f = std::env::temp_dir().join("yx-vk.c");
    std::fs::write(&f, c).unwrap();
    assert!(std::process::Command::new("cc")
        .args(["-fsyntax-only"])
        .arg(&f)
        .status()
        .unwrap()
        .success());
}
