#pragma once

#include "playback.hpp"
#include <algorithm>
#include <cmath>

namespace splitter {
    inline float amplitude(double db) {
        return static_cast<float>(std::pow(10., std::clamp(db, -36., 12.) / 20.));
    }

    struct Analysis {
        double db = 0;
        std::array<float, 48> peaks{};
        std::vector<float> clip;
    };

    // Device-only preview. Cursor and length are stereo frames, like the main transport.
    struct PreviewTransport {
        std::vector<float> clip;
        std::atomic_size_t cursor{0};
        std::atomic_bool paused{false};
        std::atomic<float> gain{1.f}, peak{0.f};

        size_t frames() const { return clip.size() / 2; }

        void render(float *out, size_t requested) {
            auto start = cursor.load();
            const auto count = paused ? 0 : std::min(requested, frames() - start);
            const float scale = gain.load();
            float level = 0;
            for (size_t i = 0; i < count * 2; ++i) {
                out[i] = std::clamp(clip[start * 2 + i] * scale, -1.f, 1.f);
                level = std::max(level, std::abs(out[i]));
            }
            std::fill(out + count * 2, out + requested * 2, 0.f);
            auto previous = peak.load();
            while (previous < level && !peak.compare_exchange_weak(previous, level)) {}
            // A seek that raced this buffer takes precedence.
            cursor.compare_exchange_strong(start, start + count);
        }
    };

    // Compare three-second passages, ignoring silence. Cap automatic gain at
    // -1 dBFS peak so a single transient can't overload the destination.
    inline Analysis analyze(const std::vector<float> &pcm, bool preview, bool quiet, double db) {
        constexpr size_t window = 3 * rate * 2;
        const size_t length = std::min(window, pcm.size());
        double energy = 0, peak = 0, low = 2, high = 0;
        size_t samples = 0, first = 0;
        for (size_t i = 0; i < pcm.size(); i += window) {
            const auto n = std::min(window, pcm.size() - i);
            double sum = 0;
            for (size_t j = i; j < i + n; ++j) {
                const double v = pcm[j];
                peak = std::max(peak, std::abs(v));
                sum += v * v;
            }
            const double power = sum / n;
            if (power < 1.e-6)
                continue;
            energy += sum;
            samples += n;
            if ((quiet && power < low) || (!quiet && power > high))
                first = std::min(i, pcm.size() - length);
            low = std::min(low, power);
            high = std::max(high, power);
        }
        Analysis result;
        // Equal time bins; preserve both channels' transients for the level graph.
        for (size_t bin = 0; bin < result.peaks.size(); ++bin) {
            const auto start = pcm.size() / 2 * bin / result.peaks.size() * 2;
            const auto end = pcm.size() / 2 * (bin + 1) / result.peaks.size() * 2;
            float maximum = 0.f;
            for (auto i = start; i < end; ++i)
                maximum = std::max(maximum, std::abs(pcm[i]));
            result.peaks[bin] = maximum;
        }
        if (samples) {
            const double target = -18. - 10. * std::log10(energy / samples);
            const double limit = -1. - 20. * std::log10(peak);
            result.db = std::clamp(std::floor(std::min(target, limit) * 10.) / 10., -36., 12.);
        }
        if (preview) {
            result.clip.resize(length);
            const auto gain = amplitude(db);
            for (size_t i = 0; i < length; ++i) {
                const float fade = static_cast<float>(std::min({i / 2, (length - 1 - i) / 2, size_t{480}})) / 480.f;
                result.clip[i] = std::clamp(pcm[first + i] * gain, -1.f, 1.f) * fade;
            }
        }
        return result;
    }
}
