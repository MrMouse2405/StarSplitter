#include "playback.hpp"
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <stdexcept>

namespace splitter {
    using Microsoft::WRL::ComPtr;

    static void check(const HRESULT result) {
        if (FAILED(result))
            throw std::runtime_error("Windows could not decode this audio. Check the codec or use an unprotected file.");
    }

    void decodeWindows(const std::wstring &path, std::vector<float> &samples, const std::atomic_bool &cancel) {
        // The decode worker needs its own COM apartment. Balance only successful initializations.
        const HRESULT com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (com != RPC_E_CHANGED_MODE)
            check(com);
        struct Apartment {
            bool owned;
            ~Apartment() { if (owned) CoUninitialize(); }
        } apartment{SUCCEEDED(com)};
        check(MFStartup(MF_VERSION));
        struct Runtime {
            ~Runtime() { MFShutdown(); }
        } runtime;

        ComPtr<IMFSourceReader> reader;
        check(MFCreateSourceReaderFromURL(path.c_str(), nullptr, &reader));
        constexpr DWORD stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM;
        check(reader->SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS, FALSE));
        check(reader->SetStreamSelection(stream, TRUE));

        // Ask Windows to decode, resample and remix to the transport's interleaved float format.
        ComPtr<IMFMediaType> format;
        check(MFCreateMediaType(&format));
        check(format->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Audio));
        check(format->SetGUID(MF_MT_SUBTYPE, MFAudioFormat_Float));
        check(format->SetUINT32(MF_MT_AUDIO_NUM_CHANNELS, 2));
        check(format->SetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, rate));
        check(format->SetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, 32));
        check(format->SetUINT32(MF_MT_AUDIO_BLOCK_ALIGNMENT, 2 * sizeof(float)));
        check(format->SetUINT32(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * 2 * sizeof(float)));
        check(reader->SetCurrentMediaType(stream, nullptr, format.Get()));

        while (!cancel.load()) {
            DWORD flags = 0;
            ComPtr<IMFSample> sample;
            check(reader->ReadSample(stream, 0, nullptr, &flags, nullptr, &sample));
            if (flags & (MF_SOURCE_READERF_ERROR | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED))
                throw std::runtime_error("Windows reported an invalid or changing audio format.");
            if (sample) {
                ComPtr<IMFMediaBuffer> buffer;
                check(sample->ConvertToContiguousBuffer(&buffer));
                DWORD bytes = 0;
                check(buffer->GetCurrentLength(&bytes));
                if (bytes % (2 * sizeof(float)))
                    throw std::runtime_error("Incomplete stereo frame.");
                const auto offset = samples.size();
                const auto count = bytes / sizeof(float);
                if (offset + count > maxSamples)
                    throw std::runtime_error("Choose files up to 20 minutes long.");
                if (bytes) {
                    samples.resize(offset + count);
                    BYTE *pcm = nullptr;
                    check(buffer->Lock(&pcm, nullptr, nullptr));
                    memcpy(samples.data() + offset, pcm, bytes);
                    check(buffer->Unlock());
                }
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM)
                break;
        }
        if (samples.empty() && !cancel.load())
            throw std::runtime_error("The audio file is empty.");
    }
} // namespace splitter
