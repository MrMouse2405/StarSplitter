#pragma once

#include <obs.h>
#include <miniaudio.h>
#include <atomic>
#include <string>
#include <vector>

namespace splitter {
    constexpr unsigned rate = 48000;
    constexpr size_t maxSamples = 20ULL * 60 * rate * 2;
    void decodeWindows(const std::wstring &path, std::vector<float> &samples, const std::atomic_bool &cancel);
    constexpr char sourceId[] = "starsplitter_line1";
    // Hidden compatibility key: saved OBS scenes still reference this exact ID.
    constexpr char legacySourceId[] = "starsplitter_instrumental";

    void registerSource();

    bool monitoring(const obs_source_t *source);

    void disableMonitoring(obs_source_t *source);

    struct Songs {
        std::vector<float> line1, line2;

        [[nodiscard]] size_t frames() const;

        void load(const std::wstring &line1Path, const std::wstring &line2Path, const std::atomic_bool &cancel);
    };

    // Only the device callback advances position. UI changes are made with the device stopped.
    struct Transport {
        Songs songs;
        std::atomic_size_t position{0};
        // Each meter holds the largest absolute sample until the next UI update.
        std::atomic<float> line1Peak{0}, line2Peak{0};
        obs_source_t *source = nullptr;

        void render(float *headphones, uint32_t frames);
    };
} // namespace splitter
