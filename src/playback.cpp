#include "playback.hpp"
#include <util/platform.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <stdexcept>
#include <windows.h>

namespace splitter {
    // OBS 33 split monitoring from track routing. Keep the OBS 31 SDK fallback.
    bool monitoring(const obs_source_t *source) {
        using Getter = bool (*)(const obs_source_t *);
        static const auto get = reinterpret_cast<Getter>(
            GetProcAddress(GetModuleHandleW(L"obs.dll"), "obs_source_get_monitoring_enabled"));
        return get ? get(source) : obs_source_get_monitoring_type(source) != OBS_MONITORING_TYPE_NONE;
    }

    void disableMonitoring(obs_source_t *source) {
        using Setter = void (*)(obs_source_t *, bool);
        static const auto set = reinterpret_cast<Setter>(
            GetProcAddress(GetModuleHandleW(L"obs.dll"), "obs_source_set_monitoring_enabled"));
        if (set)
            set(source, false);
        else
            obs_source_set_monitoring_type(source, OBS_MONITORING_TYPE_NONE);
    }

    void registerSource() {
        obs_source_info info{};
        info.id = sourceId;
        info.type = OBS_SOURCE_TYPE_INPUT;
        info.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_DO_NOT_DUPLICATE;
        info.get_name = [](void *) { return "StarSplitter Line 1"; };
        info.create = [](obs_data_t *, obs_source_t *source) -> void * {
            disableMonitoring(source);
            return source;
        };
        info.destroy = [](void *) {
        };
        obs_register_source(&info);
        info.id = legacySourceId;
        info.output_flags |= OBS_SOURCE_CAP_DISABLED;
        obs_register_source(&info);
    }

    size_t Songs::frames() const {
        auto shortest = std::min(line1.size(), line2.size());
        for (const auto &samples : extra)
            if (!samples.empty())
                shortest = std::min(shortest, samples.size());
        return shortest / 2;
    }

    // Decode once off the audio thread. Seeking then uses exact PCM offsets, even for MP3.
    void decode(const std::wstring &path, std::vector<float> &samples, const std::atomic_bool &cancel) {
        const auto dot = path.rfind(L'.');
        if (dot != std::wstring::npos) {
            const auto *ext = path.c_str() + dot;
            if (!_wcsicmp(ext, L".m4a") || !_wcsicmp(ext, L".aac") || !_wcsicmp(ext, L".wma")) {
                decodeWindows(path, samples, cancel);
                return;
            }
        }
        const auto config = ma_decoder_config_init(ma_format_f32, 2, rate);
        ma_decoder decoder{};
        if (ma_decoder_init_file_w(path.c_str(), &config, &decoder) != MA_SUCCESS)
            throw std::runtime_error("Cannot open this audio file.");
        struct Cleanup {
            ma_decoder *decoder;
            ~Cleanup() { ma_decoder_uninit(decoder); }
        } cleanup{&decoder};

        std::array<float, 8192> block{};
        while (!cancel.load()) {
            ma_uint64 count = 0;
            auto result = ma_decoder_read_pcm_frames(&decoder, block.data(), block.size() / 2, &count);
            if (result != MA_SUCCESS && result != MA_AT_END)
                throw std::runtime_error("Audio decoding failed.");
            if (samples.size() + count * 2 > maxSamples)
                throw std::runtime_error("Choose files up to 20 minutes long.");
            samples.insert(samples.end(), block.data(), block.data() + count * 2);
            if (result == MA_AT_END || !count)
                break;
        }
        if (samples.empty() && !cancel.load())
            throw std::runtime_error("The audio file is empty.");
    }

    void Songs::load(const std::wstring &line1Path, const std::wstring &line2Path, const std::atomic_bool &cancel) {
        decode(line1Path, line1, cancel);
        if (!cancel.load())
            decode(line2Path, line2, cancel);
    }

    static void measure(std::atomic<float> &meter, const float *samples, size_t count) {
        float peak = 0;
        for (size_t i = 0; i < count; ++i)
            peak = std::max(peak, std::abs(samples[i]));
        auto previous = meter.load(std::memory_order_relaxed);
        while (previous < peak && !meter.compare_exchange_weak(previous, peak, std::memory_order_relaxed)) {}
    }

    static void scale(const float *in, float *out, size_t count, float gain) {
        for (size_t i = 0; i < count; ++i)
            out[i] = std::clamp(in[i] * gain, -1.f, 1.f);
    }

    void Transport::renderSecondary(int index, float *buffer, uint32_t frames) {
        std::fill_n(buffer, frames * 2, 0.f);
        const auto cursor = position.load();
        auto &pos = secondaryPosition[index];
        // Follow the primary WASAPI clock and correct drift between hardware clocks.
        if (cursor <= pos || songs.extra[index].empty())
            return;
        if (cursor > pos + frames + rate / 50)
            pos = cursor - frames;
        const auto count = std::min<size_t>(frames, cursor - pos);
        scale(songs.extra[index].data() + 2 * pos, buffer, count * 2, gains[index + 2]);
        measure(extraPeaks[index], buffer, count * 2);
        pos += count;
    }

    void Transport::render(float *headphones, uint32_t frames) {
        const auto start = position.load();
        const auto count = std::min<size_t>(frames, songs.frames() - start);
        std::fill_n(headphones, frames * 2, 0.0f);
        if (!count || !source || !obs_source_active(source) || obs_source_removed(source) ||
            monitoring(source))
            return;

        const auto *broadcast = songs.line1.data() + start * 2;
        const float gain = gains[0];
        if (gain != 1.f) {
            // OBS consumes its input synchronously; reuse the callback's scratch space.
            scale(broadcast, headphones, 2 * count, gain);
            broadcast = headphones;
        }
        obs_source_audio audio{};
        audio.data[0] = reinterpret_cast<const uint8_t *>(broadcast);
        audio.frames = static_cast<uint32_t>(count);
        audio.speakers = SPEAKERS_STEREO;
        audio.format = AUDIO_FORMAT_FLOAT;
        audio.samples_per_sec = rate;
        audio.timestamp = os_gettime_ns();
        obs_source_output_audio(source, &audio);
        measure(line1Peak, broadcast, count * 2);
        scale(songs.line2.data() + start * 2, headphones, count * 2, gains[1]);
        measure(line2Peak, headphones, count * 2);
        position.store(start + count);
    }
} // namespace splitter
