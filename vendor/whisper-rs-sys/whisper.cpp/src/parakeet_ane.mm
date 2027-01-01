// The encoder of a 15 s window with Core ML. mel is [frame][128]; out gets [frame][1024].
#import <CoreML/CoreML.h>
#include <vector>
#include <cstdlib>
#include <cstdio>
#include <memory>
#include <mach/mach.h>

bool ane_supported(const char * path) {
    @autoreleasepool {
        if (@available(macOS 14.0, *)) {
            if (NSProcessInfo.processInfo.physicalMemory < 24ULL * 1024 * 1024 * 1024 ||
                ![NSFileManager.defaultManager fileExistsAtPath:@(path)]) return false;
        } else {
            return false;
        }
    }
    vm_statistics64_data_t vm = {};
    mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
    mach_port_t host = mach_host_self();
    auto status = host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &count);
    mach_port_deallocate(mach_task_self(), host);
    return status == KERN_SUCCESS &&
        (uint64_t(vm.free_count) + vm.inactive_count) * vm_page_size >= 4ULL * 1024 * 1024 * 1024;
}

std::shared_ptr<void> ane_load(const char * path) {
    @autoreleasepool {
        // The model uses the macOS 14 ML Program format.
        if (@available(macOS 14.0, *)) {
            MLModelConfiguration * c = [MLModelConfiguration new];
            c.computeUnits = MLComputeUnitsCPUAndNeuralEngine;
            NSError * error = nil;
            MLModel * model = [MLModel modelWithContentsOfURL:[NSURL fileURLWithPath:@(path)]
                                               configuration:c error:&error];
            if (!model) return {};
            return std::shared_ptr<void>((__bridge_retained void *)model, [](void * p){ CFRelease(p); });
        }
        return {};
    }
}
int ane_encode(void * handle, const float * mel, int frames, std::vector<float> & out) {
    @autoreleasepool {
        MLModel * model = (__bridge MLModel *)handle;
        NSError * e = nil;
        if (frames <= 0 || frames > 1501) return -1;
        MLMultiArray * m = [[MLMultiArray alloc] initWithShape:@[@1,@128,@1501] dataType:MLMultiArrayDataTypeFloat32 error:&e];
        MLMultiArray * l = [[MLMultiArray alloc] initWithShape:@[@1] dataType:MLMultiArrayDataTypeInt32 error:&e];
        if (!m || !l) return -1;
        float * d = (float *) m.dataPointer; memset(d, 0, 128 * 1501 * 4);
        const long s1 = m.strides[1].longValue;
        for (int t = 0; t < frames; ++t) for (int b = 0; b < 128; ++b) d[b * s1 + t] = mel[t * 128 + b];
        ((int32_t *) l.dataPointer)[0] = frames;
        MLDictionaryFeatureProvider * in = [[MLDictionaryFeatureProvider alloc] initWithDictionary:@{@"mel":m,@"mel_length":l} error:&e];
        if (!in) return -1;
        id<MLFeatureProvider> r = [model predictionFromFeatures:in error:&e];
        if (!r) return -1;
        MLMultiArray * o = [r featureValueForName:@"encoder"].multiArrayValue;
        MLMultiArray * length = [r featureValueForName:@"encoder_length"].multiArrayValue;
        if (length.count != 1 || o.dataType != MLMultiArrayDataTypeFloat32 ||
            o.shape.count != 3 || o.shape[1].intValue != 1024) return -1;
        const int n = length[0].intValue;
        if (n != (frames + 7) / 8 || n > o.shape[2].intValue) return -1;
        const float * x = (const float *) o.dataPointer; const long c1 = o.strides[1].longValue, c2 = o.strides[2].longValue;
        out.resize((size_t) n * 1024);
        for (int c = 0; c < 1024; ++c) for (int t = 0; t < n; ++t) out[t * 1024 + c] = x[c * c1 + t * c2];
        return n;
    }
}
