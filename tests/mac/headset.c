#define XR_USE_GRAPHICS_API_VULKAN
#include <dlfcn.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <vulkan/vulkan.h>
#include <openxr/openxr.h>
#include <openxr/openxr_loader_negotiation.h>
#include <openxr/openxr_platform.h>

enum { PICTURES = 3, CHAINS = 2, MOST = 200, NAME = 96, WORDS = 512 };

#define PERIOD 11111111L
#define SECOND 1000000000L
#define INSTANCE ((XrInstance)0x100)
#define SESSION ((XrSession)0x200)
#define HEAD ((XrSpace)0x300)
#define ROOM ((XrSpace)0x301)
#define SYSTEM 7

#define CALL(name) ((PFN_##name)vulkan.get(vulkan.instance, #name))
#define NEED(condition)                                      \
    do {                                                     \
        if (!(condition)) {                                  \
            note("WRONG line %d: %s", __LINE__, #condition); \
            return XR_ERROR_VALIDATION_FAILURE;              \
        }                                                    \
    } while (0)

typedef struct {
    char name[NAME];
    float x, y;
} Order;

typedef struct {
    XrAction action;
    XrPath path;
} Binding;

typedef struct {
    char name[NAME];
    XrActionType kind;
} Action;

static struct {
    PFN_vkGetInstanceProcAddr get;
    VkInstance instance;
    VkPhysicalDevice card;
    VkDevice device;
    VkQueue queue;
    VkCommandPool pool;
    VkCommandBuffer commands;
    VkFence fence;
    VkBuffer buffer;
    VkDeviceMemory memory;
    unsigned char *bytes;
} vulkan;

typedef struct {
    int alive, acquired, waited, last, seen;
    uint32_t next, wide, high;
    int64_t format;
    VkImage images[PICTURES];
    VkDeviceMemory memory[PICTURES];
    char noted[WORDS];
} Chain;

static Chain chains[CHAINS];

static XrSessionState coming[MOST];
static int first_coming, last_coming, new_rooms;
static XrSessionState now_in;
static int runs, paused, waited, begun, room_orders;
static XrTime shown_at;

static char paths[MOST][NAME];
static int path_count;
static Action actions[MOST];
static int action_count;
static Binding bindings[MOST];
static int binding_count;

static Order orders[MOST];
static int order_count;

static void note(const char *format, ...) {
    static FILE *file;
    if (!file)
        file = fopen(getenv("HEADSET_NOTES"), "a");
    va_list values;
    va_start(values, format);
    vfprintf(file, format, values);
    va_end(values);
    fputc('\n', file);
    fflush(file);
}

static void note_change(char *last, const char *text) {
    if (strcmp(last, text)) {
        strcpy(last, text);
        note("%s", text);
    }
}

static long now(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec * SECOND + time.tv_nsec;
}

static void read_orders(void) {
    FILE *file = fopen(getenv("HEADSET_ORDERS"), "r");
    order_count = 0;
    if (!file)
        return;
    char line[NAME * 2];
    while (order_count < MOST && fgets(line, sizeof line, file)) {
        Order *order = &orders[order_count];
        order->x = order->y = 0;
        order_count += sscanf(line, "%95s %f %f", order->name, &order->x, &order->y) > 0;
    }
    fclose(file);
}

static const Order *order(const char *name) {
    static const Order none;
    for (int i = 0; i < order_count; i++)
        if (!strcmp(orders[i].name, name))
            return &orders[i];
    return &none;
}

static void come(XrSessionState state) {
    coming[last_coming++ % MOST] = state;
}

static XrResult fill(uint32_t room, uint32_t *count, void *to, const void *from, uint32_t have,
                     size_t size) {
    *count = have;
    if (!room)
        return XR_SUCCESS;
    if (room < have)
        return XR_ERROR_SIZE_INSUFFICIENT;
    memcpy(to, from, have * size);
    return XR_SUCCESS;
}

static XrResult extensions(const char *layer, uint32_t room, uint32_t *count,
                           XrExtensionProperties *to) {
    NEED(!layer);
    const char *names[] = {"XR_KHR_composition_layer_depth", XR_KHR_VULKAN_ENABLE_EXTENSION_NAME};
    *count = 2;
    if (!room)
        return XR_SUCCESS;
    for (int i = 0; i < 2; i++) {
        NEED(to[i].type == XR_TYPE_EXTENSION_PROPERTIES);
        strcpy(to[i].extensionName, names[i]);
        to[i].extensionVersion = 8;
    }
    return XR_SUCCESS;
}

static XrResult create_instance(const XrInstanceCreateInfo *wish, XrInstance *made) {
    NEED(wish->type == XR_TYPE_INSTANCE_CREATE_INFO && wish->enabledExtensionCount == 1);
    NEED(!strcmp(wish->enabledExtensionNames[0], XR_KHR_VULKAN_ENABLE_EXTENSION_NAME));
    NEED(XR_VERSION_MAJOR(wish->applicationInfo.apiVersion) == 1);
    *made = INSTANCE;
    note("instance for %s", wish->applicationInfo.applicationName);
    return XR_SUCCESS;
}

static XrResult get_system(XrInstance instance, const XrSystemGetInfo *wish, XrSystemId *system) {
    NEED(instance == INSTANCE && wish->formFactor == XR_FORM_FACTOR_HEAD_MOUNTED_DISPLAY);
    if (getenv("HEADSET_MISSING"))
        return XR_ERROR_FORM_FACTOR_UNAVAILABLE;
    *system = SYSTEM;
    return XR_SUCCESS;
}

static XrResult about_system(XrInstance instance, XrSystemId system, XrSystemProperties *about) {
    NEED(system == SYSTEM && about->type == XR_TYPE_SYSTEM_PROPERTIES);
    about->systemId = SYSTEM;
    strcpy(about->systemName, "Stand-in");
    about->graphicsProperties.maxSwapchainImageWidth = 4096;
    about->graphicsProperties.maxSwapchainImageHeight = 2048;
    about->graphicsProperties.maxLayerCount = 16;
    return XR_SUCCESS;
}

static XrResult blends(XrInstance instance, XrSystemId system, XrViewConfigurationType views,
                       uint32_t room, uint32_t *count, XrEnvironmentBlendMode *to) {
    NEED(views == XR_VIEW_CONFIGURATION_TYPE_PRIMARY_STEREO);
    XrEnvironmentBlendMode mode = XR_ENVIRONMENT_BLEND_MODE_OPAQUE;
    return fill(room, count, to, &mode, 1, sizeof mode);
}

static XrResult instance_extensions(XrInstance instance, XrSystemId system, uint32_t room,
                                    uint32_t *count, char *to) {
    static const char names[] = "VK_KHR_external_memory_capabilities VK_YX_not_there";
    return fill(room, count, to, names, sizeof names, 1);
}

static XrResult device_extensions(XrInstance instance, XrSystemId system, uint32_t room,
                                  uint32_t *count, char *to) {
    static const char names[] = "VK_KHR_external_memory_fd VK_YX_not_there VK_KHR_swapchain";
    return fill(room, count, to, names, sizeof names, 1);
}

static XrResult requirements(XrInstance instance, XrSystemId system,
                             XrGraphicsRequirementsVulkanKHR *needs) {
    NEED(needs->type == XR_TYPE_GRAPHICS_REQUIREMENTS_VULKAN_KHR);
    needs->minApiVersionSupported = XR_MAKE_VERSION(1, 0, 0);
    needs->maxApiVersionSupported = XR_MAKE_VERSION(1, 4, 0);
    return XR_SUCCESS;
}

static XrResult card(XrInstance instance, XrSystemId system, VkInstance inst,
                     VkPhysicalDevice *made) {
    void *library = dlopen("libvulkan.so.1", RTLD_NOW);
    vulkan.get = (PFN_vkGetInstanceProcAddr)dlsym(library, "vkGetInstanceProcAddr");
    vulkan.instance = inst;
    VkPhysicalDevice cards[16];
    uint32_t count = 16;
    CALL(vkEnumeratePhysicalDevices)(inst, &count, cards);
    const char *wanted = getenv("HEADSET_CARD");
    uint32_t index = wanted ? atoi(wanted) : 0;
    NEED(index < count);
    *made = vulkan.card = cards[index];
    VkPhysicalDeviceProperties about;
    CALL(vkGetPhysicalDeviceProperties)(vulkan.card, &about);
    fprintf(stderr, "the headset is at card %u: %s\n", index, about.deviceName);
    return XR_SUCCESS;
}

static uint32_t memory_kind(uint32_t usable, VkMemoryPropertyFlags flags) {
    VkPhysicalDeviceMemoryProperties about;
    CALL(vkGetPhysicalDeviceMemoryProperties)(vulkan.card, &about);
    for (uint32_t i = 0; i < about.memoryTypeCount; i++)
        if (usable >> i & 1 && (about.memoryTypes[i].propertyFlags & flags) == flags)
            return i;
    return 0;
}

static XrResult create_session(XrInstance instance, const XrSessionCreateInfo *wish,
                               XrSession *made) {
    const XrGraphicsBindingVulkanKHR *binding = wish->next;
    NEED(wish->type == XR_TYPE_SESSION_CREATE_INFO && wish->systemId == SYSTEM);
    NEED(binding && binding->type == XR_TYPE_GRAPHICS_BINDING_VULKAN_KHR);
    NEED(binding->instance == vulkan.instance && binding->physicalDevice == vulkan.card);
    vulkan.device = binding->device;
    CALL(vkGetDeviceQueue)(vulkan.device, binding->queueFamilyIndex, binding->queueIndex,
                           &vulkan.queue);
    VkCommandPoolCreateInfo pool = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
        .queueFamilyIndex = binding->queueFamilyIndex,
    };
    NEED(!CALL(vkCreateCommandPool)(vulkan.device, &pool, 0, &vulkan.pool));
    VkCommandBufferAllocateInfo commands = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        .commandPool = vulkan.pool,
        .commandBufferCount = 1,
    };
    NEED(!CALL(vkAllocateCommandBuffers)(vulkan.device, &commands, &vulkan.commands));
    VkFenceCreateInfo fence = {.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    NEED(!CALL(vkCreateFence)(vulkan.device, &fence, 0, &vulkan.fence));
    *made = SESSION;
    come(XR_SESSION_STATE_IDLE);
    come(XR_SESSION_STATE_READY);
    return XR_SUCCESS;
}

static XrResult destroy_session(XrSession session) {
    NEED(session == SESSION && !chains[0].alive && !chains[1].alive);
    CALL(vkDestroyFence)(vulkan.device, vulkan.fence, 0);
    CALL(vkDestroyCommandPool)(vulkan.device, vulkan.pool, 0);
    note("session closed");
    return XR_SUCCESS;
}

static void follow_orders(void) {
    read_orders();
    int pause = order("pause")->x != 0;
    if (pause && runs && !paused) {
        come(XR_SESSION_STATE_VISIBLE);
        come(XR_SESSION_STATE_SYNCHRONIZED);
        come(XR_SESSION_STATE_STOPPING);
        paused = 1;
    } else if (!pause && paused && !runs) {
        come(XR_SESSION_STATE_READY);
        paused = 0;
    }
    int rooms = (int)order("rooms")->x;
    new_rooms += rooms != room_orders;
    room_orders = rooms;
}

static XrResult poll_event(XrInstance instance, XrEventDataBuffer *event) {
    static const char *names[] = {"unknown", "idle",     "ready", "synchronized", "visible",
                                  "focused", "stopping", "loss",  "exiting"};
    NEED(instance == INSTANCE && event->type == XR_TYPE_EVENT_DATA_BUFFER);
    follow_orders();
    if (new_rooms) {
        new_rooms--;
        XrEventDataReferenceSpaceChangePending *news = (void *)event;
        news->type = XR_TYPE_EVENT_DATA_REFERENCE_SPACE_CHANGE_PENDING;
        news->session = SESSION;
        news->referenceSpaceType = XR_REFERENCE_SPACE_TYPE_LOCAL;
        return XR_SUCCESS;
    }
    if (first_coming == last_coming)
        return XR_EVENT_UNAVAILABLE;
    now_in = coming[first_coming++ % MOST];
    note("state %s", names[now_in]);
    XrEventDataSessionStateChanged *news = (void *)event;
    news->type = XR_TYPE_EVENT_DATA_SESSION_STATE_CHANGED;
    news->session = SESSION;
    news->state = now_in;
    return XR_SUCCESS;
}

static XrResult begin_session(XrSession session, const XrSessionBeginInfo *wish) {
    NEED(now_in == XR_SESSION_STATE_READY && !runs);
    NEED(wish->primaryViewConfigurationType == XR_VIEW_CONFIGURATION_TYPE_PRIMARY_STEREO);
    runs = 1;
    come(XR_SESSION_STATE_SYNCHRONIZED);
    come(XR_SESSION_STATE_VISIBLE);
    come(XR_SESSION_STATE_FOCUSED);
    return XR_SUCCESS;
}

static XrResult end_session(XrSession session) {
    NEED(now_in == XR_SESSION_STATE_STOPPING && runs && !begun);
    runs = 0;
    come(XR_SESSION_STATE_IDLE);
    return XR_SUCCESS;
}

static XrResult create_space(XrSession session, const XrReferenceSpaceCreateInfo *wish,
                             XrSpace *made) {
    NEED(wish->type == XR_TYPE_REFERENCE_SPACE_CREATE_INFO);
    NEED(wish->poseInReferenceSpace.orientation.w == 1);
    if (wish->referenceSpaceType == XR_REFERENCE_SPACE_TYPE_VIEW)
        *made = HEAD;
    else if (wish->referenceSpaceType == XR_REFERENCE_SPACE_TYPE_LOCAL)
        *made = ROOM;
    else
        return XR_ERROR_REFERENCE_SPACE_UNSUPPORTED;
    return XR_SUCCESS;
}

static XrResult locate(XrSpace space, XrSpace base, XrTime time, XrSpaceLocation *place) {
    NEED(space == HEAD && base == ROOM && time > 0 && place->type == XR_TYPE_SPACE_LOCATION);
    float half = order("head")->x / 2;
    place->locationFlags =
        XR_SPACE_LOCATION_ORIENTATION_VALID_BIT | XR_SPACE_LOCATION_POSITION_VALID_BIT;
    place->pose = (XrPosef){{0, sinf(half), 0, cosf(half)}, {0.25f, 0.5f, 0}};
    return XR_SUCCESS;
}

static XrResult formats(XrSession session, uint32_t room, uint32_t *count, int64_t *to) {
    static const int64_t known[] = {VK_FORMAT_R8G8B8A8_SRGB, VK_FORMAT_B8G8R8A8_SRGB,
                                    VK_FORMAT_D32_SFLOAT};
    return fill(room, count, to, known, 3, sizeof *known);
}

static VkDeviceMemory give_memory(VkMemoryRequirements needs, VkMemoryPropertyFlags flags) {
    VkMemoryAllocateInfo wish = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
        .allocationSize = needs.size,
        .memoryTypeIndex = memory_kind(needs.memoryTypeBits, flags),
    };
    VkDeviceMemory memory = 0;
    CALL(vkAllocateMemory)(vulkan.device, &wish, 0, &memory);
    return memory;
}

static Chain *chain_of(XrSwapchain swapchain) {
    Chain *chain = (Chain *)swapchain;
    return chain >= chains && chain < chains + CHAINS && chain->alive ? chain : 0;
}

static XrResult create_chain(XrSession session, const XrSwapchainCreateInfo *wish,
                             XrSwapchain *made) {
    Chain *chain = chains[0].alive ? &chains[1] : &chains[0];
    NEED(wish->type == XR_TYPE_SWAPCHAIN_CREATE_INFO && !chain->alive);
    NEED(wish->sampleCount == 1 && wish->faceCount == 1 && wish->arraySize == 1);
    NEED(wish->mipCount == 1 && wish->usageFlags & XR_SWAPCHAIN_USAGE_TRANSFER_DST_BIT);
    memset(chain, 0, sizeof *chain);
    chain->alive = 1;
    chain->last = chain->acquired = -1;
    chain->wide = wish->width;
    chain->high = wish->height;
    chain->format = wish->format;
    for (int i = 0; i < PICTURES; i++) {
        VkImageCreateInfo image = {
            .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            .imageType = VK_IMAGE_TYPE_2D,
            .format = wish->format,
            .extent = {wish->width, wish->height, 1},
            .mipLevels = 1,
            .arrayLayers = 1,
            .samples = VK_SAMPLE_COUNT_1_BIT,
            .usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
                     VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
        };
        NEED(!CALL(vkCreateImage)(vulkan.device, &image, 0, &chain->images[i]));
        VkMemoryRequirements needs;
        CALL(vkGetImageMemoryRequirements)(vulkan.device, chain->images[i], &needs);
        chain->memory[i] = give_memory(needs, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        NEED(!CALL(vkBindImageMemory)(vulkan.device, chain->images[i], chain->memory[i], 0));
    }
    note("chain %ux%u format %ld", chain->wide, chain->high, (long)chain->format);
    *made = (XrSwapchain)chain;
    return XR_SUCCESS;
}

static XrResult destroy_chain(XrSwapchain swapchain) {
    Chain *chain = chain_of(swapchain);
    NEED(chain);
    for (int i = 0; i < PICTURES; i++) {
        CALL(vkDestroyImage)(vulkan.device, chain->images[i], 0);
        CALL(vkFreeMemory)(vulkan.device, chain->memory[i], 0);
    }
    chain->alive = 0;
    return XR_SUCCESS;
}

static XrResult chain_images(XrSwapchain swapchain, uint32_t room, uint32_t *count,
                             XrSwapchainImageBaseHeader *to) {
    Chain *chain = chain_of(swapchain);
    NEED(chain);
    *count = PICTURES;
    if (!room)
        return XR_SUCCESS;
    XrSwapchainImageVulkanKHR *images = (void *)to;
    for (int i = 0; i < PICTURES; i++) {
        NEED(images[i].type == XR_TYPE_SWAPCHAIN_IMAGE_VULKAN_KHR);
        images[i].image = chain->images[i];
    }
    return XR_SUCCESS;
}

static XrResult acquire(XrSwapchain swapchain, const XrSwapchainImageAcquireInfo *info,
                        uint32_t *index) {
    Chain *chain = chain_of(swapchain);
    NEED(chain && chain->acquired < 0 && runs);
    chain->acquired = *index = chain->next++ % PICTURES;
    chain->waited = 0;
    return XR_SUCCESS;
}

static XrResult wait_image(XrSwapchain swapchain, const XrSwapchainImageWaitInfo *info) {
    Chain *chain = chain_of(swapchain);
    NEED(chain && chain->acquired >= 0 && !chain->waited && info->timeout > 0);
    static int calls;
    if (calls++ % 50 == 3)
        return XR_TIMEOUT_EXPIRED;
    chain->waited = 1;
    return XR_SUCCESS;
}

static XrResult release(XrSwapchain swapchain, const XrSwapchainImageReleaseInfo *info) {
    Chain *chain = chain_of(swapchain);
    NEED(chain && chain->acquired >= 0 && chain->waited);
    chain->last = chain->acquired;
    chain->seen = 0;
    chain->acquired = -1;
    return XR_SUCCESS;
}

static XrResult wait_frame(XrSession session, const XrFrameWaitInfo *info, XrFrameState *frame) {
    NEED(runs && frame->type == XR_TYPE_FRAME_STATE);
    if (order("lost")->x)
        return XR_ERROR_SESSION_LOST;
    long time = (now() / PERIOD + 1) * PERIOD;
    struct timespec until = {time / SECOND, time % SECOND};
    clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &until, 0);
    waited++;
    frame->predictedDisplayTime = shown_at = time + 2 * PERIOD;
    frame->predictedDisplayPeriod = PERIOD;
    frame->shouldRender = now_in >= XR_SESSION_STATE_VISIBLE;
    return XR_SUCCESS;
}

static XrResult begin_frame(XrSession session, const XrFrameBeginInfo *info) {
    NEED(waited == 1 && !begun);
    waited = 0;
    begun = 1;
    return XR_SUCCESS;
}

static void change(VkImage image, VkImageLayout from, VkImageLayout to) {
    VkImageMemoryBarrier barrier = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT,
        .dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT,
        .oldLayout = from,
        .newLayout = to,
        .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
        .image = image,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };
    CALL(vkCmdPipelineBarrier)(vulkan.commands, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                               VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, 0, 0, 0, 1, &barrier);
}

static const char *color_at(const Chain *chain, float x, float y) {
    static const char *names[] = {"dark", "red",  "green", "yellow",
                                  "blue", "pink", "cyan",  "white"};
    uint32_t row = y * chain->high, column = x * chain->wide;
    const unsigned char *pixel = vulkan.bytes + 4ul * (row * chain->wide + column);
    int swapped = chain->format == VK_FORMAT_B8G8R8A8_SRGB;
    int red = pixel[swapped ? 2 : 0] > 128;
    int green = pixel[1] > 128;
    int blue = pixel[swapped ? 0 : 2] > 128;
    return names[red | green << 1 | blue << 2];
}

static XrResult look_at(Chain *chain) {
    if (chain->seen++)
        return XR_SUCCESS;
    VkBufferCreateInfo buffer = {
        .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
        .size = 4ul * chain->wide * chain->high,
        .usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    };
    NEED(!CALL(vkCreateBuffer)(vulkan.device, &buffer, 0, &vulkan.buffer));
    VkMemoryRequirements needs;
    CALL(vkGetBufferMemoryRequirements)(vulkan.device, vulkan.buffer, &needs);
    vulkan.memory = give_memory(
        needs, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    NEED(!CALL(vkBindBufferMemory)(vulkan.device, vulkan.buffer, vulkan.memory, 0));
    NEED(!CALL(vkMapMemory)(vulkan.device, vulkan.memory, 0, VK_WHOLE_SIZE, 0,
                            (void **)&vulkan.bytes));

    VkImage image = chain->images[chain->last];
    VkCommandBufferBeginInfo begin = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CALL(vkBeginCommandBuffer)(vulkan.commands, &begin);
    change(image, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    VkBufferImageCopy whole = {
        .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
        .imageExtent = {chain->wide, chain->high, 1},
    };
    CALL(vkCmdCopyImageToBuffer)(vulkan.commands, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                 vulkan.buffer, 1, &whole);
    change(image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
    CALL(vkEndCommandBuffer)(vulkan.commands);
    VkSubmitInfo submit = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
        .commandBufferCount = 1,
        .pCommandBuffers = &vulkan.commands,
    };
    NEED(!CALL(vkQueueSubmit)(vulkan.queue, 1, &submit, vulkan.fence));
    NEED(!CALL(vkWaitForFences)(vulkan.device, 1, &vulkan.fence, 1, 5 * SECOND));
    CALL(vkResetFences)(vulkan.device, 1, &vulkan.fence);
    char text[WORDS];
    snprintf(text, sizeof text, "picture %ux%u %s %s %s %s", chain->wide, chain->high,
             color_at(chain, .25f, .25f), color_at(chain, .75f, .25f), color_at(chain, .25f, .75f),
             color_at(chain, .75f, .75f));
    note_change(chain->noted, text);
    CALL(vkDestroyBuffer)(vulkan.device, vulkan.buffer, 0);
    CALL(vkFreeMemory)(vulkan.device, vulkan.memory, 0);
    return XR_SUCCESS;
}

static XrResult find_views(XrSession session, const XrViewLocateInfo *ask, XrViewState *state,
                           uint32_t room, uint32_t *count, XrView *views) {
    NEED(ask->type == XR_TYPE_VIEW_LOCATE_INFO && state->type == XR_TYPE_VIEW_STATE);
    NEED(ask->viewConfigurationType == XR_VIEW_CONFIGURATION_TYPE_PRIMARY_STEREO);
    NEED(ask->space == ROOM && ask->displayTime == shown_at && room == 2);
    state->viewStateFlags = XR_VIEW_STATE_ORIENTATION_VALID_BIT | XR_VIEW_STATE_POSITION_VALID_BIT;
    *count = 2;
    for (int i = 0; i < 2; i++) {
        NEED(views[i].type == XR_TYPE_VIEW);
        views[i].pose = (XrPosef){{0, 0, 0, 1}, {i ? .03f : -.03f, 0, 0}};
        views[i].fov = (XrFovf){-.8f, .8f, .7f, -.7f};
    }
    return XR_SUCCESS;
}

static XrResult check_picture(const XrSwapchainSubImage *picture) {
    Chain *chain = chain_of(picture->swapchain);
    NEED(chain && chain->last >= 0 && !picture->imageArrayIndex);
    XrRect2Di area = picture->imageRect;
    NEED(!area.offset.x && !area.offset.y);
    NEED(area.extent.width == (int)chain->wide && area.extent.height == (int)chain->high);
    return look_at(chain);
}

static XrResult check_backdrop(const XrCompositionLayerProjection *layer) {
    NEED(layer->type == XR_TYPE_COMPOSITION_LAYER_PROJECTION && layer->space == ROOM);
    NEED(layer->viewCount == 2);
    for (int i = 0; i < 2; i++) {
        const XrCompositionLayerProjectionView *view = &layer->views[i];
        NEED(view->type == XR_TYPE_COMPOSITION_LAYER_PROJECTION_VIEW);
        NEED(view->pose.position.x == (i ? .03f : -.03f) && view->pose.orientation.w == 1);
        NEED(view->fov.angleLeft == -.8f && view->fov.angleDown == -.7f);
        NEED(!check_picture(&view->subImage));
    }
    return XR_SUCCESS;
}

static XrResult check_screen(const XrCompositionLayerQuad *quad) {
    static char last[WORDS];
    NEED(quad->type == XR_TYPE_COMPOSITION_LAYER_QUAD && quad->space == ROOM);
    NEED(quad->eyeVisibility == XR_EYE_VISIBILITY_BOTH);
    char text[WORDS];
    snprintf(text, sizeof text, "screen at %.2f %.2f %.2f turned %.2f size %.2f %.2f",
             quad->pose.position.x, quad->pose.position.y, quad->pose.position.z,
             2 * atan2f(quad->pose.orientation.y, quad->pose.orientation.w), quad->size.width,
             quad->size.height);
    note_change(last, text);
    return check_picture(&quad->subImage);
}

static XrResult end_frame(XrSession session, const XrFrameEndInfo *end) {
    NEED(begun && end->type == XR_TYPE_FRAME_END_INFO && end->displayTime == shown_at);
    NEED(end->environmentBlendMode == XR_ENVIRONMENT_BLEND_MODE_OPAQUE);
    begun = 0;
    if (!end->layerCount)
        return XR_SUCCESS;
    NEED(!check_backdrop((const void *)end->layers[0]));
    if (end->layerCount == 1)
        return XR_SUCCESS;
    NEED(end->layerCount == 2);
    return check_screen((const void *)end->layers[1]);
}

static XrResult path_of(XrInstance instance, const char *text, XrPath *path) {
    NEED(path_count < MOST && strlen(text) < NAME);
    for (int i = 0; i < path_count; i++)
        if (!strcmp(paths[i], text)) {
            *path = i + 1;
            return XR_SUCCESS;
        }
    strcpy(paths[path_count], text);
    *path = ++path_count;
    return XR_SUCCESS;
}

static XrResult create_set(XrInstance instance, const XrActionSetCreateInfo *wish,
                           XrActionSet *made) {
    NEED(wish->type == XR_TYPE_ACTION_SET_CREATE_INFO && *wish->localizedActionSetName);
    *made = (XrActionSet)0x500;
    return XR_SUCCESS;
}

static XrResult create_action(XrActionSet set, const XrActionCreateInfo *wish, XrAction *made) {
    NEED(set == (XrActionSet)0x500 && action_count < MOST && *wish->localizedActionName);
    for (const char *letter = wish->actionName; *letter; letter++)
        NEED((*letter >= 'a' && *letter <= 'z') || *letter == '_');
    strcpy(actions[action_count].name, wish->actionName);
    actions[action_count].kind = wish->actionType;
    *made = (XrAction)(uintptr_t)++action_count;
    return XR_SUCCESS;
}

static XrResult suggest(XrInstance instance, const XrInteractionProfileSuggestedBinding *wish) {
    NEED(wish->interactionProfile && wish->interactionProfile <= path_count);
    if (strcmp(paths[wish->interactionProfile - 1],
               "/interaction_profiles/oculus/touch_controller"))
        return XR_SUCCESS;
    for (uint32_t i = 0; i < wish->countSuggestedBindings; i++) {
        const XrActionSuggestedBinding *binding = &wish->suggestedBindings[i];
        NEED(binding->action && binding->binding);
        bindings[binding_count++] = (Binding){binding->action, binding->binding};
    }
    return XR_SUCCESS;
}

static XrResult attach(XrSession session, const XrSessionActionSetsAttachInfo *wish) {
    NEED(session == SESSION && wish->countActionSets == 1 && binding_count);
    return XR_SUCCESS;
}

static XrResult sync_actions(XrSession session, const XrActionsSyncInfo *wish) {
    NEED(wish->countActiveActionSets == 1);
    return now_in == XR_SESSION_STATE_FOCUSED ? XR_SUCCESS : XR_SESSION_NOT_FOCUSED;
}

static const char *place_of(XrAction action) {
    for (int i = 0; i < binding_count; i++)
        if (bindings[i].action == action)
            return paths[bindings[i].path - 1];
    return "";
}

static const Order *state_of(XrAction action, XrActionType kind, XrBool32 *active) {
    static const Order none;
    *active = 0;
    if (actions[(uintptr_t)action - 1].kind != kind) {
        note("WRONG kind of action %s", actions[(uintptr_t)action - 1].name);
        return &none;
    }
    *active = now_in == XR_SESSION_STATE_FOCUSED && order("controllers")->x;
    return *active ? order(place_of(action)) : &none;
}

static XrResult state_float(XrSession session, const XrActionStateGetInfo *ask,
                            XrActionStateFloat *state) {
    NEED(state->type == XR_TYPE_ACTION_STATE_FLOAT);
    const Order *found = state_of(ask->action, XR_ACTION_TYPE_FLOAT_INPUT, &state->isActive);
    state->currentState = found->x;
    return XR_SUCCESS;
}

static XrResult state_vector(XrSession session, const XrActionStateGetInfo *ask,
                             XrActionStateVector2f *state) {
    NEED(state->type == XR_TYPE_ACTION_STATE_VECTOR2F);
    const Order *found = state_of(ask->action, XR_ACTION_TYPE_VECTOR2F_INPUT, &state->isActive);
    state->currentState = (XrVector2f){found->x, found->y};
    return XR_SUCCESS;
}

static XrResult shake(XrSession session, const XrHapticActionInfo *where,
                      const XrHapticBaseHeader *what) {
    static char last[MOST][WORDS];
    const XrHapticVibration *vibration = (const void *)what;
    NEED(vibration->type == XR_TYPE_HAPTIC_VIBRATION && vibration->duration > 0);
    char text[WORDS];
    snprintf(text, sizeof text, "shake %s %.2f", place_of(where->action), vibration->amplitude);
    note_change(last[(uintptr_t)where->action], text);
    return XR_SUCCESS;
}

static XrResult hold_still(XrSession session, const XrHapticActionInfo *where) {
    note("still %s", place_of(where->action));
    return XR_SUCCESS;
}

static XrResult find(XrInstance instance, const char *name, PFN_xrVoidFunction *function) {
    static const struct {
        const char *name;
        void *function;
    } functions[] = {
        {"xrEnumerateInstanceExtensionProperties", extensions},
        {"xrCreateInstance", create_instance},
        {"xrGetSystem", get_system},
        {"xrGetSystemProperties", about_system},
        {"xrEnumerateEnvironmentBlendModes", blends},
        {"xrGetVulkanInstanceExtensionsKHR", instance_extensions},
        {"xrGetVulkanDeviceExtensionsKHR", device_extensions},
        {"xrGetVulkanGraphicsRequirementsKHR", requirements},
        {"xrGetVulkanGraphicsDeviceKHR", card},
        {"xrCreateSession", create_session},
        {"xrDestroySession", destroy_session},
        {"xrPollEvent", poll_event},
        {"xrBeginSession", begin_session},
        {"xrEndSession", end_session},
        {"xrCreateReferenceSpace", create_space},
        {"xrLocateSpace", locate},
        {"xrLocateViews", find_views},
        {"xrEnumerateSwapchainFormats", formats},
        {"xrCreateSwapchain", create_chain},
        {"xrDestroySwapchain", destroy_chain},
        {"xrEnumerateSwapchainImages", chain_images},
        {"xrAcquireSwapchainImage", acquire},
        {"xrWaitSwapchainImage", wait_image},
        {"xrReleaseSwapchainImage", release},
        {"xrWaitFrame", wait_frame},
        {"xrBeginFrame", begin_frame},
        {"xrEndFrame", end_frame},
        {"xrStringToPath", path_of},
        {"xrCreateActionSet", create_set},
        {"xrCreateAction", create_action},
        {"xrSuggestInteractionProfileBindings", suggest},
        {"xrAttachSessionActionSets", attach},
        {"xrSyncActions", sync_actions},
        {"xrGetActionStateFloat", state_float},
        {"xrGetActionStateVector2f", state_vector},
        {"xrApplyHapticFeedback", shake},
        {"xrStopHapticFeedback", hold_still},
    };

    *function = 0;
    for (size_t i = 0; i < sizeof functions / sizeof *functions; i++)
        if (!strcmp(functions[i].name, name)) {
            if (!instance && i > 1)
                return XR_ERROR_HANDLE_INVALID;
            *function = (PFN_xrVoidFunction)functions[i].function;
            return XR_SUCCESS;
        }
    note("WRONG function %s", name);
    return XR_ERROR_FUNCTION_UNSUPPORTED;
}

XrResult xrNegotiateLoaderRuntimeInterface(const XrNegotiateLoaderInfo *loader,
                                           XrNegotiateRuntimeRequest *request) {
    NEED(loader->structType == XR_LOADER_INTERFACE_STRUCT_LOADER_INFO);
    NEED(loader->structSize == sizeof *loader && request->structSize == sizeof *request);
    NEED(request->structType == XR_LOADER_INTERFACE_STRUCT_RUNTIME_REQUEST);
    NEED(loader->minInterfaceVersion <= XR_CURRENT_LOADER_RUNTIME_VERSION);
    NEED(loader->maxInterfaceVersion >= XR_CURRENT_LOADER_RUNTIME_VERSION);
    request->runtimeInterfaceVersion = XR_CURRENT_LOADER_RUNTIME_VERSION;
    request->runtimeApiVersion = XR_API_VERSION_1_0;
    request->getInstanceProcAddr = (PFN_xrGetInstanceProcAddr)find;
    return XR_SUCCESS;
}
