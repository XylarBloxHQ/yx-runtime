#include <vulkan/vulkan.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#define CHECK(x)                                 \
    do {                                         \
        VkResult r_ = (x);                       \
        if (r_) {                                \
            fprintf(stderr, "%s: %d\n", #x, r_); \
            return r_;                           \
        }                                        \
    } while (0)

static VkInstance I;
static VkPhysicalDevice P;
static VkDevice D;
static VkQueue Q;
static VkCommandPool cp;
static VkCommandBuffer cb;
static VkFence fence;
static VkSampler smp;
static VkQueryPool qp;
static float period;
static VkBuffer arena, near_;
static VkDeviceMemory am, nm;
static uint8_t *map;
static VkDeviceAddress base;
static VkPhysicalDeviceMemoryProperties mp;

#define ARENA (8u << 20)
#define F(n) static PFN_##n n##_

F(vkCmdBindTransformFeedbackBuffersEXT);
F(vkCmdBeginTransformFeedbackEXT);
F(vkCmdEndTransformFeedbackEXT);
F(vkGetPipelineExecutablePropertiesKHR);
F(vkGetPipelineExecutableStatisticsKHR);

struct tex {
    int32_t dim, array, kind, ms, storage, binding, w, h, d, layers;
    uint32_t data, size;
};

struct job {
    int32_t stage;
    const uint32_t *code;
    uint32_t words;
    const uint32_t *other;
    uint32_t other_words;
    int32_t ntex;
    struct tex *tex;
    int32_t nsmp;
    int32_t *smp;
    int32_t nubo;

    struct {
        int32_t binding;
        uint32_t at, size;
    } *ubo;

    int32_t nout;
    int32_t *out;
    int32_t depth;
    uint32_t push[64];
    uint32_t w, h, local[3], groups[3];
    uint32_t result;
    int32_t nattr;

    struct {
        int32_t location, kind, n;
        uint32_t at;
    } *attr;

    uint32_t repeat;
    double ns;
};

static uint32_t mem(uint32_t bits, VkMemoryPropertyFlags f) {
    for (uint32_t i = 0; i < mp.memoryTypeCount; i++)
        if (bits >> i & 1 && (mp.memoryTypes[i].propertyFlags & f) == f)
            return i;
    return 0;
}

int gpu_open(uint8_t **m, uint64_t *addr) {
    VkApplicationInfo ai = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    VkInstanceCreateInfo ii = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &ai};
    CHECK(vkCreateInstance(&ii, 0, &I));
    uint32_t n = 1;
    vkEnumeratePhysicalDevices(I, &n, &P);
    if (!n)
        return -1;
    VkPhysicalDeviceProperties pp;
    vkGetPhysicalDeviceProperties(P, &pp);
    period = pp.limits.timestampPeriod;
    vkGetPhysicalDeviceMemoryProperties(P, &mp);
    VkPhysicalDevicePipelineExecutablePropertiesFeaturesKHR fe = {
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_EXECUTABLE_PROPERTIES_FEATURES_KHR};
    VkPhysicalDeviceTransformFeedbackFeaturesEXT fx = {
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TRANSFORM_FEEDBACK_FEATURES_EXT, &fe};
    VkPhysicalDeviceVulkan13Features f3 = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES,
                                           &fx};
    VkPhysicalDeviceVulkan12Features f2 = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES,
                                           &f3};
    VkPhysicalDeviceVulkan11Features f1 = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES,
                                           &f2};
    VkPhysicalDeviceFeatures2 f = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, &f1};
    vkGetPhysicalDeviceFeatures2(P, &f);
    f.features.robustBufferAccess = 0;
    float pr = 0;
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1,
                                  .pQueuePriorities = &pr};
    const char *ext[] = {"VK_EXT_transform_feedback", "VK_KHR_pipeline_executable_properties"};
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
                             &f,
                             .queueCreateInfoCount = 1,
                             .pQueueCreateInfos = &qi,
                             .enabledExtensionCount = 2,
                             .ppEnabledExtensionNames = ext};
    if (vkCreateDevice(P, &di, 0, &D) == VK_ERROR_EXTENSION_NOT_PRESENT) {
        fx.pNext = 0;
        di.enabledExtensionCount = 1;
        CHECK(vkCreateDevice(P, &di, 0, &D));
    }

    vkGetDeviceQueue(D, 0, 0, &Q);

#define G(n) n##_ = (PFN_##n)vkGetDeviceProcAddr(D, #n)
    G(vkCmdBindTransformFeedbackBuffersEXT);
    G(vkCmdBeginTransformFeedbackEXT);
    G(vkCmdEndTransformFeedbackEXT);
    G(vkGetPipelineExecutablePropertiesKHR);
    G(vkGetPipelineExecutableStatisticsKHR);
    VkCommandPoolCreateInfo ci = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
                                  .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT};
    CHECK(vkCreateCommandPool(D, &ci, 0, &cp));
    VkCommandBufferAllocateInfo ca = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
                                      .commandPool = cp, .commandBufferCount = 1};
    CHECK(vkAllocateCommandBuffers(D, &ca, &cb));
    VkFenceCreateInfo fi = {VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    CHECK(vkCreateFence(D, &fi, 0, &fence));
    VkQueryPoolCreateInfo qc = {VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO,
                                .queryType = VK_QUERY_TYPE_TIMESTAMP, .queryCount = 2};
    CHECK(vkCreateQueryPool(D, &qc, 0, &qp));
    for (int k = 0; k < 2; k++) {
        VkBufferCreateInfo bi = {
            VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = ARENA,
            .usage = 0x200bf | VK_BUFFER_USAGE_TRANSFORM_FEEDBACK_BUFFER_BIT_EXT};
        VkBuffer *b = k ? &near_ : &arena;
        CHECK(vkCreateBuffer(D, &bi, 0, b));
        VkMemoryRequirements r;
        vkGetBufferMemoryRequirements(D, *b, &r);
        VkMemoryAllocateFlagsInfo mf = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO,
                                        .flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT};
        VkMemoryAllocateInfo ma = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &mf, r.size,
                                   mem(r.memoryTypeBits, k ? 1 : 14)};
        CHECK(vkAllocateMemory(D, &ma, 0, k ? &nm : &am));
        CHECK(vkBindBufferMemory(D, *b, k ? nm : am, 0));
    }

    CHECK(vkMapMemory(D, am, 0, ARENA, 0, (void **)&map));
    VkBufferDeviceAddressInfo bd = {VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, .buffer = near_};
    base = vkGetBufferDeviceAddress(D, &bd);
    *m = map;
    *addr = base;
    VkSamplerCreateInfo si = {VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO, .maxLod = 0};
    return vkCreateSampler(D, &si, 0, &smp);
}

static void barrier(void) {
    VkMemoryBarrier b = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, .srcAccessMask = 0x18000,
                         .dstAccessMask = 0x18000};
    vkCmdPipelineBarrier(cb, 0x10000, 0x10000, 0, 1, &b, 0, 0, 0, 0);
}

static VkImage image(VkImageCreateInfo *ii, int view, int kind, VkImageView *v,
                     VkDeviceMemory *dm) {
    VkImage i;
    vkCreateImage(D, ii, 0, &i);
    VkMemoryRequirements r;
    vkGetImageMemoryRequirements(D, i, &r);
    VkMemoryAllocateInfo ma = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, r.size,
                               mem(r.memoryTypeBits, 1)};
    vkAllocateMemory(D, &ma, 0, dm);
    vkBindImageMemory(D, i, *dm, 0);
    VkImageViewCreateInfo vi = {VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = i,
                                .viewType = view, .format = ii->format,
                                .subresourceRange = {kind == 9 ? 2 : 1, 0, 1, 0, ii->arrayLayers}};
    vkCreateImageView(D, &vi, 0, v);
    VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                              .dstAccessMask = 0x18000,
                              .newLayout = 1,
                              .srcQueueFamilyIndex = ~0u,
                              .dstQueueFamilyIndex = ~0u,
                              .image = i,
                              .subresourceRange = vi.subresourceRange};
    vkCmdPipelineBarrier(cb, 1, 0x10000, 0, 0, 0, 0, 0, 1, &b);
    return i;
}

int gpu_run(struct job *j) {
    static const VkFormat fmt[] = {VK_FORMAT_R32G32B32A32_SFLOAT, VK_FORMAT_R32G32B32A32_SINT,
                                   VK_FORMAT_R32G32B32A32_UINT};
    VkCommandBufferBeginInfo bi = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO, .flags = 1};
    vkBeginCommandBuffer(cb, &bi);
    VkBufferCopy whole = {0, 0, ARENA};
    vkCmdCopyBuffer(cb, arena, near_, 1, &whole);
    barrier();
    VkImage im[40] = {0};
    VkImageView iv[40] = {0};
    VkDeviceMemory dm[40] = {0};
    int n = 0;
    VkDescriptorSetLayoutBinding lb[128];
    VkWriteDescriptorSet wr[128];
    VkDescriptorImageInfo ii_[128];
    VkDescriptorBufferInfo bb[32];
    int nb = 0;
    VkShaderStageFlags all = j->stage == 0 ? 1 : j->stage == 1 ? 16 : 32;
    for (int i = 0; i < j->ntex; i++, n++) {
        struct tex *t = &j->tex[i];
        int cube = t->dim == 3;
        VkImageCreateInfo ii = {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
                                .flags = cube ? 16 : 0,
                                .imageType = t->dim == 0   ? 0
                                             : t->dim == 2 ? 2
                                                           : 1,
                                .format = fmt[t->kind],
                                .extent = {t->w, t->h, t->d},
                                .mipLevels = 1,
                                .arrayLayers = t->layers,
                                .samples = t->ms ? 4 : 1,
                                .usage = 7 | (t->storage ? 8 : 0)};
        int view = t->dim == 0   ? (t->array ? 4 : 0)
                   : t->dim == 1 ? (t->array ? 5 : 1)
                   : t->dim == 2 ? 2
                   : t->array    ? 6
                                 : 3;
        im[n] = image(&ii, view, 0, &iv[n], &dm[n]);
        if (t->ms) {
            VkClearColorValue c;
            memcpy(&c, map + t->data, 16);
            VkImageSubresourceRange r = {1, 0, 1, 0, t->layers};
            vkCmdClearColorImage(cb, im[n], 1, &c, 1, &r);
        } else {
            VkBufferImageCopy c = {.bufferOffset = t->data,
                                   .imageSubresource = {1, 0, 0, t->layers},
                                   .imageExtent = ii.extent};
            vkCmdCopyBufferToImage(cb, near_, im[n], 1, 1, &c);
        }

        lb[nb] = (VkDescriptorSetLayoutBinding){t->binding, t->storage ? 3 : 2, 1, all};
        ii_[nb] = (VkDescriptorImageInfo){0, iv[n], 1};
        wr[nb] = (VkWriteDescriptorSet){
            VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstBinding = t->binding, .descriptorCount = 1,
            .descriptorType = t->storage ? 3 : 2, .pImageInfo = &ii_[nb]};
        nb++;
    }

    for (int i = 0; i < j->nsmp; i++, nb++) {
        lb[nb] = (VkDescriptorSetLayoutBinding){j->smp[i], 0, 1, all};
        ii_[nb] = (VkDescriptorImageInfo){smp};
        wr[nb] =
            (VkWriteDescriptorSet){VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstBinding = j->smp[i],
                                   .descriptorCount = 1, .pImageInfo = &ii_[nb]};
    }

    for (int i = 0; i < j->nubo; i++, nb++) {
        lb[nb] = (VkDescriptorSetLayoutBinding){j->ubo[i].binding, 6, 1, all};
        bb[i] = (VkDescriptorBufferInfo){near_, j->ubo[i].at, j->ubo[i].size};
        wr[nb] = (VkWriteDescriptorSet){VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                                        .dstBinding = j->ubo[i].binding, .descriptorCount = 1,
                                        .descriptorType = 6, .pBufferInfo = &bb[i]};
    }

    VkDescriptorSetLayoutCreateInfo li = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
                                          .bindingCount = nb, .pBindings = lb};
    VkDescriptorSetLayout sl, el;
    CHECK(vkCreateDescriptorSetLayout(D, &li, 0, &sl));
    li.bindingCount = 0;
    vkCreateDescriptorSetLayout(D, &li, 0, &el);
    int set = j->stage == 1;
    VkDescriptorSetLayout ls[2] = {set ? el : sl, sl};
    VkPushConstantRange pr = {j->stage == 2 ? 32 : 17, 0, 256};
    VkPipelineLayoutCreateInfo pi = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
                                     .setLayoutCount = 1 + set, .pSetLayouts = ls,
                                     .pushConstantRangeCount = 1, .pPushConstantRanges = &pr};
    VkPipelineLayout pl;
    CHECK(vkCreatePipelineLayout(D, &pi, 0, &pl));
    VkDescriptorPoolSize ps[] = {{0, 64}, {2, 64}, {3, 64}, {6, 64}};
    VkDescriptorPoolCreateInfo di = {VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 1,
                                     .poolSizeCount = 4, .pPoolSizes = ps};
    VkDescriptorPool dp;
    vkCreateDescriptorPool(D, &di, 0, &dp);
    VkDescriptorSetAllocateInfo da = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, 0, dp, 1,
                                      &sl};
    VkDescriptorSet ds;
    CHECK(vkAllocateDescriptorSets(D, &da, &ds));
    for (int i = 0; i < nb; i++)
        wr[i].dstSet = ds;
    vkUpdateDescriptorSets(D, nb, wr, 0, 0);
    VkShaderModule m[2] = {0};
    VkShaderModuleCreateInfo si = {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, 0, 0, j->words * 4,
                                   j->code};
    CHECK(vkCreateShaderModule(D, &si, 0, &m[0]));
    if (j->other_words) {
        si.codeSize = j->other_words * 4;
        si.pCode = j->other;
        CHECK(vkCreateShaderModule(D, &si, 0, &m[1]));
    }

    VkPipeline p = 0;
    VkSpecializationMapEntry me[] = {{0, 0, 4}, {1, 4, 4}, {2, 8, 4}};
    VkSpecializationInfo sp = {3, me, 12, j->local};
    VkPipelineBindPoint bp = j->stage == 2;
    int first = n;
    int stats = getenv("AIR_STATS") != 0;
    VkPipelineCreateFlags pf = stats ? VK_PIPELINE_CREATE_CAPTURE_STATISTICS_BIT_KHR : 0;
    if (j->stage == 2) {
        VkComputePipelineCreateInfo c = {
            VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .flags = pf,
            .stage = {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = 32,
                      .module = m[0], .pName = "main", .pSpecializationInfo = &sp},
            .layout = pl};
        CHECK(vkCreateComputePipelines(D, 0, 1, &c, 0, &p));
    } else {
        VkPipelineShaderStageCreateInfo st[2] = {
            {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = 1, .module = m[j->stage],
             .pName = "main"},
            {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = 16, .module = m[0],
             .pName = "main"}};
        VkVertexInputBindingDescription vb[32];
        VkVertexInputAttributeDescription va[32];
        for (int i = 0; i < j->nattr; i++) {
            vb[i] = (VkVertexInputBindingDescription){i, 16, 0};
            va[i] = (VkVertexInputAttributeDescription){j->attr[i].location, i,
                                                        fmt[j->attr[i].kind], 0};
        }

        VkPipelineVertexInputStateCreateInfo vi = {
            VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
            .vertexBindingDescriptionCount = j->nattr, .pVertexBindingDescriptions = vb,
            .vertexAttributeDescriptionCount = j->nattr, .pVertexAttributeDescriptions = va};
        VkPipelineInputAssemblyStateCreateInfo ia = {
            VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
            .topology = j->repeat ? 3 : 0};
        VkViewport vp = {0, 0, j->w, j->h, 0, 1};
        VkRect2D sc = {{0, 0}, {j->w, j->h}};
        VkPipelineViewportStateCreateInfo vs = {
            VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, .viewportCount = 1,
            .pViewports = &vp, .scissorCount = 1, .pScissors = &sc};
        VkPipelineRasterizationStateCreateInfo rs = {
            VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
            .rasterizerDiscardEnable = j->stage == 0, .lineWidth = 1};
        VkPipelineMultisampleStateCreateInfo ms = {
            VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = 1};
        VkPipelineDepthStencilStateCreateInfo dsi = {
            VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO, .depthTestEnable = j->depth,
            .depthWriteEnable = j->depth, .depthCompareOp = 7};
        VkPipelineColorBlendAttachmentState ba[8];
        VkFormat of[8];
        for (int i = 0; i < j->nout; i++) {
            ba[i] = (VkPipelineColorBlendAttachmentState){.colorWriteMask = 15};
            of[i] = j->out[i] < 0 ? 0 : fmt[j->out[i]];
        }
        VkPipelineColorBlendStateCreateInfo cs = {
            VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = j->nout,
            .pAttachments = ba};
        VkPipelineRenderingCreateInfo ri = {
            VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO, .colorAttachmentCount = j->nout,
            .pColorAttachmentFormats = of,
            .depthAttachmentFormat = j->depth ? VK_FORMAT_D32_SFLOAT : 0};
        VkGraphicsPipelineCreateInfo gi = {VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
                                           &ri,
                                           pf,
                                           1 + (j->stage == 1),
                                           st,
                                           &vi,
                                           &ia,
                                           0,
                                           &vs,
                                           &rs,
                                           &ms,
                                           &dsi,
                                           &cs,
                                           0,
                                           pl};
        CHECK(vkCreateGraphicsPipelines(D, 0, 1, &gi, 0, &p));
    }

    if (stats) {
        VkPipelineInfoKHR in = {VK_STRUCTURE_TYPE_PIPELINE_INFO_KHR, 0, p};
        uint32_t c = 8;
        VkPipelineExecutablePropertiesKHR ep[8];
        for (int i = 0; i < 8; i++)
            ep[i] = (VkPipelineExecutablePropertiesKHR){
                VK_STRUCTURE_TYPE_PIPELINE_EXECUTABLE_PROPERTIES_KHR};
        vkGetPipelineExecutablePropertiesKHR_(D, &in, &c, ep);
        for (uint32_t e = 0; e < c; e++) {
            if (!(ep[e].stages & all))
                continue;
            VkPipelineExecutableInfoKHR ei = {VK_STRUCTURE_TYPE_PIPELINE_EXECUTABLE_INFO_KHR, 0, p,
                                              e};
            VkPipelineExecutableStatisticKHR es[32];
            uint32_t k = 32;
            for (int i = 0; i < 32; i++)
                es[i] = (VkPipelineExecutableStatisticKHR){
                    VK_STRUCTURE_TYPE_PIPELINE_EXECUTABLE_STATISTIC_KHR};
            vkGetPipelineExecutableStatisticsKHR_(D, &ei, &k, es);
            printf("STATS");
            for (uint32_t i = 0; i < k; i++)
                printf(" %s=%llu;", es[i].name, (unsigned long long)es[i].value.u64);
            printf("\n");
        }
    }

    vkCmdBindPipeline(cb, bp, p);
    if (nb)
        vkCmdBindDescriptorSets(cb, bp, pl, set, 1, &ds, 0, 0);
    vkCmdPushConstants(cb, pl, pr.stageFlags, 0, 256, j->push);
    vkCmdResetQueryPool(cb, qp, 0, 2);
    vkCmdWriteTimestamp(cb, 0x10000, qp, 0);
    if (j->stage == 2)
        vkCmdDispatch(cb, j->groups[0], j->groups[1], j->groups[2]);
    else {
        VkRenderingAttachmentInfo ra[9] = {0};
        for (int i = 0; i < j->nout + 1; i++) {
            int dep = i == j->nout;
            if (dep ? !j->depth : j->out[i] < 0) {
                ra[i].sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
                continue;
            }
            VkImageCreateInfo ii = {VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
                                    .imageType = 1,
                                    .format = dep ? VK_FORMAT_D32_SFLOAT : fmt[j->out[i]],
                                    .extent = {j->w, j->h, 1},
                                    .mipLevels = 1,
                                    .arrayLayers = 1,
                                    .samples = 1,
                                    .usage = dep ? 33 : 17};
            im[n] = image(&ii, 1, dep ? 9 : 0, &iv[n], &dm[n]);
            ra[i] = (VkRenderingAttachmentInfo){VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO,
                                                .imageView = iv[n], .imageLayout = 1, .loadOp = 1};
            if (dep)
                ra[i].clearValue.depthStencil.depth = 0.123f;
            else {
                for (int c = 0; c < 4; c++)
                    ra[i].clearValue.color.uint32[c] = 0x4640e400;
            }
            n++;
        }

        VkRenderingInfo re = {VK_STRUCTURE_TYPE_RENDERING_INFO,
                              .renderArea = {{0, 0}, {j->w, j->h}},
                              .layerCount = 1,
                              .colorAttachmentCount = j->nout,
                              .pColorAttachments = ra,
                              .pDepthAttachment = j->depth ? &ra[j->nout] : 0};
        vkCmdBeginRendering(cb, &re);
        for (int i = 0; i < j->nattr; i++) {
            VkDeviceSize at = j->attr[i].at;
            vkCmdBindVertexBuffers(cb, i, 1, &near_, &at);
        }
        if (j->stage == 0) {
            VkDeviceSize at = j->result, sz = 1 << 20;
            vkCmdBindTransformFeedbackBuffersEXT_(cb, 0, 1, &near_, &at, &sz);
            vkCmdBeginTransformFeedbackEXT_(cb, 0, 0, 0, 0);
        }

        if (j->repeat)
            vkCmdDraw(cb, 3, j->repeat, 0, 0);
        else
            vkCmdDraw(cb, j->w * j->h, 1, 0, 0);
        if (j->stage == 0)
            vkCmdEndTransformFeedbackEXT_(cb, 0, 0, 0, 0);
        vkCmdEndRendering(cb);
    }

    vkCmdWriteTimestamp(cb, 0x10000, qp, 1);
    barrier();
    uint32_t at = j->result;
    if (j->stage == 1 && !j->repeat)
        for (int i = 0, k = first; i < j->nout + j->depth; i++) {
            int dep = i == j->nout;
            if (!dep && j->out[i] < 0)
                continue;
            VkBufferImageCopy c = {.bufferOffset = at + i * 65536,
                                   .imageSubresource = {dep ? 2 : 1, 0, 0, 1},
                                   .imageExtent = {j->w, j->h, 1}};
            vkCmdCopyImageToBuffer(cb, im[k++], 1, near_, 1, &c);
        }
    for (int i = 0; i < j->ntex; i++)
        if (j->tex[i].storage) {
            VkBufferImageCopy c = {.bufferOffset = j->tex[i].data,
                                   .imageSubresource = {1, 0, 0, j->tex[i].layers},
                                   .imageExtent = {j->tex[i].w, j->tex[i].h, j->tex[i].d}};
            vkCmdCopyImageToBuffer(cb, im[i], 1, near_, 1, &c);
        }
    barrier();
    vkCmdCopyBuffer(cb, near_, arena, 1, &whole);
    vkEndCommandBuffer(cb);
    VkSubmitInfo su = {VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1,
                       .pCommandBuffers = &cb};
    CHECK(vkQueueSubmit(Q, 1, &su, fence));
    CHECK(vkWaitForFences(D, 1, &fence, 1, 5000000000ull));
    vkResetFences(D, 1, &fence);
    uint64_t ts[2] = {0};
    vkGetQueryPoolResults(D, qp, 0, 2, 16, ts, 8, 1);
    j->ns = (ts[1] - ts[0]) * (double)period;
    for (int i = 0; i < n; i++) {
        vkDestroyImageView(D, iv[i], 0);
        vkDestroyImage(D, im[i], 0);
        vkFreeMemory(D, dm[i], 0);
    }

    vkDestroyPipeline(D, p, 0);
    vkDestroyShaderModule(D, m[0], 0);
    if (m[1])
        vkDestroyShaderModule(D, m[1], 0);
    vkDestroyDescriptorPool(D, dp, 0);
    vkDestroyPipelineLayout(D, pl, 0);
    vkDestroyDescriptorSetLayout(D, sl, 0);
    vkDestroyDescriptorSetLayout(D, el, 0);
    return 0;
}
