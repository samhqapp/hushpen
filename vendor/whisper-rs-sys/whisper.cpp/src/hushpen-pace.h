#pragma once
#include <atomic>

// The app can hold a speech model back before each step of its work: iOS ends an app in the
// background that uses too much CPU time. Without a hook this costs one load.
inline std::atomic<void (*)(void)> & hushpen_pace_hook() {
    static std::atomic<void (*)(void)> hook{nullptr};
    return hook;
}

inline void hushpen_pace() {
    if (auto hook = hushpen_pace_hook().load(std::memory_order_acquire)) {
        hook();
    }
}
