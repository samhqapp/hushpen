/* The Vulkan loader, opened when ggml first asks for it instead of linked at start, so a
 * computer without libvulkan (vulkan-1.dll on Windows) still starts the worker and runs every
 * model on the CPU.
 * ggml-vulkan reaches the loader through vkGetInstanceProcAddr (Vulkan-Hpp dynamic dispatch)
 * plus the three functions it calls by name below, so these symbols replace the library.
 * The three are called only on a device, which needs an instance, which needs the loader.
 * hushpen-llm builds this file too. */
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <dlfcn.h>
#include <pthread.h>
#endif
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef void (*hushpen_vk_fn)(void);
typedef hushpen_vk_fn (*hushpen_vk_get_proc)(void *instance, const char *name);

typedef hushpen_vk_fn (*hushpen_vk_device_proc)(void *device, const char *name);
typedef void (*hushpen_vk_features2)(void *device, void *features);
typedef void (*hushpen_vk_copy_buffer)(void *commands, uint64_t from, uint64_t to, uint32_t count,
                                       const void *regions);

static hushpen_vk_get_proc real_get_proc;
static hushpen_vk_device_proc real_device_proc;
static hushpen_vk_features2 real_features2;
static hushpen_vk_copy_buffer real_copy_buffer;

#ifdef _WIN32
static INIT_ONCE opened = INIT_ONCE_STATIC_INIT;

static BOOL CALLBACK open_loader(PINIT_ONCE once, PVOID parameter, PVOID *context) {
    (void)once;
    (void)parameter;
    (void)context;
    /* Drivers install the loader in System32. No other folder is searched. */
    HMODULE lib = LoadLibraryExW(L"vulkan-1.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (lib) {
        real_get_proc = (hushpen_vk_get_proc)GetProcAddress(lib, "vkGetInstanceProcAddr");
        real_device_proc = (hushpen_vk_device_proc)GetProcAddress(lib, "vkGetDeviceProcAddr");
        real_features2 =
            (hushpen_vk_features2)GetProcAddress(lib, "vkGetPhysicalDeviceFeatures2");
        real_copy_buffer = (hushpen_vk_copy_buffer)GetProcAddress(lib, "vkCmdCopyBuffer");
    }
    return TRUE;
}

static void open_once(void) {
    InitOnceExecuteOnce(&opened, open_loader, NULL, NULL);
}
#else
static pthread_once_t opened = PTHREAD_ONCE_INIT;

static void open_loader(void) {
    void *lib = dlopen("libvulkan.so.1", RTLD_NOW | RTLD_LOCAL);
    if (lib) {
        real_get_proc = (hushpen_vk_get_proc)dlsym(lib, "vkGetInstanceProcAddr");
        real_device_proc = (hushpen_vk_device_proc)dlsym(lib, "vkGetDeviceProcAddr");
        real_features2 = (hushpen_vk_features2)dlsym(lib, "vkGetPhysicalDeviceFeatures2");
        real_copy_buffer = (hushpen_vk_copy_buffer)dlsym(lib, "vkCmdCopyBuffer");
    }
}

static void open_once(void) {
    pthread_once(&opened, open_loader);
}
#endif

hushpen_vk_fn vkGetDeviceProcAddr(void *device, const char *name) {
    open_once();
    return real_device_proc ? real_device_proc(device, name) : NULL;
}

void vkGetPhysicalDeviceFeatures2(void *device, void *features) {
    open_once();
    if (real_features2) {
        real_features2(device, features);
    }
}

void vkCmdCopyBuffer(void *commands, uint64_t from, uint64_t to, uint32_t count,
                     const void *regions) {
    open_once();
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
    open_once();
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
