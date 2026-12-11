/* The Vulkan loader, opened when ggml first asks for it instead of linked at start, so a
 * computer without libvulkan still starts the worker and runs every model on the CPU.
 * ggml-vulkan reaches the loader through vkGetInstanceProcAddr (Vulkan-Hpp dynamic dispatch)
 * plus the three functions it calls by name below, so these symbols replace the library.
 * The three are called only on a device, which needs an instance, which needs the loader.
 * hushpen-llm builds this file too. */
#include <dlfcn.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef void (*hushpen_vk_fn)(void);
typedef hushpen_vk_fn (*hushpen_vk_get_proc)(void *instance, const char *name);

static hushpen_vk_get_proc real_get_proc;
static hushpen_vk_fn (*real_device_proc)(void *, const char *);
static void (*real_features2)(void *, void *);
static void (*real_copy_buffer)(void *, uint64_t, uint64_t, uint32_t, const void *);
static pthread_once_t opened = PTHREAD_ONCE_INIT;

static void open_loader(void) {
    void *lib = dlopen("libvulkan.so.1", RTLD_NOW | RTLD_LOCAL);
    if (lib) {
        real_get_proc = (hushpen_vk_get_proc)dlsym(lib, "vkGetInstanceProcAddr");
        real_device_proc = dlsym(lib, "vkGetDeviceProcAddr");
        real_features2 = dlsym(lib, "vkGetPhysicalDeviceFeatures2");
        real_copy_buffer = dlsym(lib, "vkCmdCopyBuffer");
    }
}

hushpen_vk_fn vkGetDeviceProcAddr(void *device, const char *name) {
    pthread_once(&opened, open_loader);
    return real_device_proc ? real_device_proc(device, name) : NULL;
}

void vkGetPhysicalDeviceFeatures2(void *device, void *features) {
    pthread_once(&opened, open_loader);
    if (real_features2) {
        real_features2(device, features);
    }
}

void vkCmdCopyBuffer(void *commands, uint64_t from, uint64_t to, uint32_t count,
                     const void *regions) {
    pthread_once(&opened, open_loader);
    if (real_copy_buffer) {
        real_copy_buffer(commands, from, to, count, regions);
    }
}

/* VK_ERROR_INITIALIZATION_FAILED: ggml catches the error and registers no Vulkan device. */
static int no_version(unsigned *version) {
    (void)version;
    return -3;
}

static int no_instance(const void *info, const void *allocator, void **instance) {
    (void)info;
    (void)allocator;
    (void)instance;
    return -3;
}

hushpen_vk_fn vkGetInstanceProcAddr(void *instance, const char *name) {
    pthread_once(&opened, open_loader);
    if (real_get_proc) {
        return real_get_proc(instance, name);
    }
    if (strcmp(name, "vkEnumerateInstanceVersion") == 0) {
        return (hushpen_vk_fn)no_version;
    }
    if (strcmp(name, "vkCreateInstance") == 0) {
        return (hushpen_vk_fn)no_instance;
    }
    return NULL;
}
