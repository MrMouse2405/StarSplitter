#include "playback.hpp"
#include "controller.hpp"
#include "balance.hpp"
#include <obs-frontend-api.h>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QPointer>
#include <QProcess>
#include <QSaveFile>
#include <QSet>
#include <QTimer>
#include <QUuid>
#include <future>
#include <memory>
#include <utility>
#include <mmdeviceapi.h>
#include <wrl/client.h>

namespace {
    using namespace splitter;
    using Source = std::unique_ptr<obs_source_t, decltype(&obs_source_release)>;

    QString defaultEndpoint() {
        Microsoft::WRL::ComPtr<IMMDeviceEnumerator> enumerator;
        Microsoft::WRL::ComPtr<IMMDevice> device;
        LPWSTR id = nullptr;
        if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator))) ||
            FAILED(enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &device)) || FAILED(device->GetId(&id)))
            return {};
        auto result = QString::fromWCharArray(id);
        CoTaskMemFree(id);
        return result;
    }

    struct Routes {
        QStringList outputs;
        QString conflict;
        Source input{nullptr, obs_source_release};
        bool multiple = false;

        static bool inspect(void *data, obs_source_t *source) {
            auto &routes = *static_cast<Routes *>(data);
            const auto *id = obs_source_get_unversioned_id(source);
            if (obs_source_removed(source))
                return true;
            if ((strcmp(id, sourceId) == 0 || strcmp(id, legacySourceId) == 0) && obs_source_active(source)) {
                if (routes.input)
                    routes.multiple = true;
                else
                    routes.input.reset(obs_source_get_ref(source));
            }
            if (strcmp(id, "wasapi_output_capture") == 0 && !obs_source_muted(source)) {
                auto *settings = obs_source_get_settings(source);
                auto output = QString::fromUtf8(obs_data_get_string(settings, "device_id"));
                obs_data_release(settings);
                if (output.isEmpty() || output.compare("default", Qt::CaseInsensitive) == 0)
                    output = defaultEndpoint();
                if (output.isEmpty() || routes.outputs.contains(output, Qt::CaseInsensitive))
                    routes.conflict = QString::fromUtf8(obs_source_get_name(source));
            }
            return true;
        }
    };

    QString uuid() {
        return QUuid::createUuid().toString(QUuid::WithoutBraces);
    }

    int findId(const QJsonArray &items, const QString &id) {
        for (int i = 0; i < items.size(); ++i)
            if (items.at(i).toObject()["id"].toString() == id)
                return i;
        return -1;
    }

    class Controller final : public QObject {
        Transport transport;
        Source input{nullptr, obs_source_release};
        ma_context context{};
        ma_device device{};

        struct Output {
            ma_device device{};
            Transport *transport{};
            int index{};
        };

        std::array<std::unique_ptr<Output>, maxLines - 2> secondary;
        QJsonArray outputs;
        int lineCount() const { return 2 + static_cast<int>(outputs.size()); }
        bool initialized = false;
        bool opened = false;
        std::vector<ma_device_id> endpoints;
        std::atomic_bool cancel{false};
        std::future<Songs> pending;
        QString executable, settings, endpoint, error;
        QString activeList, activeSet;
        QJsonArray lists, devices;
        QJsonObject removedLive;
        QString nextAfterLive;
        int removedCount = 0;
        struct ScanResult {
            QSet<QString> missing;
            QHash<QString, QString> stamps;
        };
        static QString fileStamp(const QString &path) {
            WIN32_FILE_ATTRIBUTE_DATA info{};
            if (!GetFileAttributesExW(QDir::toNativeSeparators(path).toStdWString().c_str(),
                                      GetFileExInfoStandard, &info))
                return {};
            return stampOf(info);
        }
        static QString stampOf(const WIN32_FILE_ATTRIBUTE_DATA &info) {
            return QString("%1:%2:%3:%4").arg(info.ftLastWriteTime.dwHighDateTime)
                .arg(info.ftLastWriteTime.dwLowDateTime).arg(info.nFileSizeHigh).arg(info.nFileSizeLow);
        }
        QJsonObject measurements;
        bool sendGraphs = true;
        std::future<ScanResult> scan;
        QJsonArray scannedLists;
        int scanTicks = 0;
        bool awaitingLibrary = false;

        enum class StartMode { Queued, Explicit, Automatic };

        StartMode afterLoad = StartMode::Queued;
        bool autoplay = false;
        QLocalServer server;
        QPointer<QLocalSocket> client;
        QProcess window;
        QTimer timer;

        struct BalanceJob {
            QString playlist, mode, label, setId, destination, path, stamp;
            QJsonArray sets;
            int index = 0, line = 0, lines = 0, output = 1;
            std::atomic_bool cancelled{false};
            std::future<Analysis> work;
            PreviewTransport preview;
            bool listening = false;
            bool busy() const { return !mode.isEmpty(); }
        } job;

        void applyGains(const QJsonObject &item) {
            const auto gains = item["gains"].toArray();
            for (int n = 0; n < maxLines; ++n)
                transport.gains[n] = amplitude(gains.at(n).toDouble());
        }

        void stopTest() {
            if (job.listening)
                ma_device_uninit(&device);
            job.listening = false;
            job.cancelled = true;
            std::vector<float>().swap(job.preview.clip);
            job.preview.cursor = 0;
            job.preview.peak = 0;
            job.preview.paused = false;
            job.mode.clear();
            job.label.clear();
        }

        void refreshOutputs() {
            devices = {};
            endpoints.clear();
            ma_device_info *available = nullptr;
            ma_uint32 count = 0;
            if (!initialized || ma_context_get_devices(&context, &available, &count, nullptr, nullptr) != MA_SUCCESS) {
                error = "WASAPI unavailable. Check Windows sound settings.";
                return;
            }
            for (ma_uint32 i = 0; i < count; ++i) {
                endpoints.push_back(available[i].id);
                devices.append(QJsonObject{
                    {"id", QString::fromWCharArray(available[i].id.wasapi)},
                    {"name", QString::fromUtf8(available[i].name)}
                });
            }
        }

        void stop(const QString &message = {}) {
            for (auto &out: secondary) {
                if (out)
                    ma_device_uninit(&out->device);
                out.reset();
            }
            if (opened) {
                ma_device_uninit(&device);
                opened = false;
            }
            transport.source = nullptr;
            input.reset();
            afterLoad = StartMode::Queued;
            error = message;
            transport.line1Peak = 0;
            transport.line2Peak = 0;
            for (auto &peak: transport.extraPeaks)
                peak = 0;
        }

        void clearAudio() {
            stop();
            cancel = true;
            if (pending.valid())
                pending.wait();
            pending = {};
            cancel = false;
            transport.songs = {};
            transport.position = 0;
            activeSet.clear();
            activeList.clear();
            removedLive = {};
            nextAfterLive.clear();
        }

        // step() passes activeList, which clearAudio() resets. Keep a value copy.
        void load(QString list, const QJsonObject &item, const StartMode mode = StartMode::Queued) {
            clearAudio();
            activeList = list;
            activeSet = item["id"].toString();
            afterLoad = mode;
            applyGains(item);
            pending = std::async(std::launch::async, [this, line1 = item["line1"].toString().toStdWString(),
                                     paths = item["extra"].toArray(),
                                     line2 = item["line2"].toString().toStdWString()] {
                                     Songs songs;
                                     songs.load(line1, line2, cancel);
                                     for (int i = 0; i < paths.size() && i < maxLines - 2 && !cancel.load(); ++i)
                                         if (!paths.at(i).toString().isEmpty())
                                             decode(paths.at(i).toString().toStdWString(), songs.extra[i], cancel);
                                     return songs;
                                 });
        }

        bool checkRoutes(const bool preview = false) {
            const auto &target = preview ? job.destination : endpoint;
            if (target.isEmpty() || findId(devices, target) < 0) {
                stop(preview ? "Choose a device for the test output in Settings." : "Select a headphone device first.");
                return false;
            }
            Routes routes;
            routes.outputs.append(target);
            for (int i = 0; !preview && i < outputs.size(); ++i) {
                if (transport.songs.extra[i].empty())
                    continue;
                const auto id = outputs.at(i).toString();
                if (routes.outputs.contains(id, Qt::CaseInsensitive) || findId(devices, id) < 0) {
                    stop(QString("Select a separate Output %1 device in Settings for Line %2.").arg(i + 2).arg(i + 3));
                    return false;
                }
                routes.outputs.append(id);
            }
            obs_enum_sources(Routes::inspect, &routes);
            if (!routes.conflict.isEmpty()) {
                stop("Output captured by “" + routes.conflict + "”. Mute that capture or change its device.");
                return false;
            }
            if (preview)
                return true;
            if (!routes.input || routes.multiple || (input && input != routes.input)) {
                stop("Use one active StarSplitter Line 1 source in the live scene.");
                return false;
            }
            if (!input)
                input = std::move(routes.input);
            if (monitoring(input.get()))
                disableMonitoring(input.get());
            return true;
        }

        void start() {
            if (opened || !transport.songs.frames() || !checkRoutes())
                return;
            if (transport.position >= transport.songs.frames())
                transport.position = 0;
            transport.source = input.get();
            auto config = ma_device_config_init(ma_device_type_playback);
            config.playback.pDeviceID = &endpoints[findId(devices, endpoint)];
            config.playback.format = ma_format_f32;
            config.playback.channels = 2;
            config.sampleRate = rate;
            config.wasapi.noAutoStreamRouting = MA_TRUE;
            config.pUserData = &transport;
            config.dataCallback = [](ma_device *device, void *output, const void *, ma_uint32 frames) {
                static_cast<Transport *>(device->pUserData)->render(static_cast<float *>(output), frames);
            };
            for (int i = 0; i < outputs.size(); ++i) {
                if (transport.songs.extra[i].empty())
                    continue;
                auto out = std::make_unique<Output>();
                out->transport = &transport;
                out->index = i;
                auto extra = config;
                extra.pUserData = out.get();
                extra.playback.pDeviceID = &endpoints[findId(devices, outputs.at(i).toString())];
                extra.dataCallback = [](ma_device *d, void *buffer, const void *, ma_uint32 frames) {
                    auto *stream = static_cast<Output *>(d->pUserData);
                    stream->transport->renderSecondary(stream->index, static_cast<float *>(buffer), frames);
                };
                transport.secondaryPosition[i] = transport.position.load();
                if (ma_device_init(&context, &extra, &out->device) == MA_SUCCESS)
                    secondary[i] = std::move(out);
                if (!secondary[i] || ma_device_start(&secondary[i]->device) != MA_SUCCESS) {
                    stop(QString("Cannot start Output %1. Check Settings.").arg(i + 2));
                    return;
                }
            }
            opened = ma_device_init(&context, &config, &device) == MA_SUCCESS;
            if (!opened || ma_device_start(&device) != MA_SUCCESS) {
                stop("Cannot start headphones. Refresh and select an available device.");
                return;
            }
            error.clear();
        }

        void send(const QJsonObject &data) const {
            if (client && client->state() == QLocalSocket::ConnectedState && client->bytesToWrite() < 1024 * 1024)
                client->write(QJsonDocument(data).toJson(QJsonDocument::Compact) + '\n');
        }

        void snapshot() {
            // A fully decoded live set can finish even if its files disappear.
            if (!opened && !removedLive.isEmpty())
                clearAudio();
            if (!client || awaitingLibrary)
                return;
            QJsonArray frames, peaks;
            for (int i = 0; i < outputs.size(); ++i) {
                frames.append(static_cast<int>(transport.songs.extra[i].size() / 2));
                peaks.append(transport.extraPeaks[i].exchange(0));
            }
            send({
                {"type", "state"}, {"playing", opened}, {"loading", pending.valid()},
                {"autoplay", autoplay},
                {"balance", job.label},
                {"balanceJob", QJsonObject{
                    {"mode", job.mode}, {"playlist", job.playlist}, {"id", job.setId},
                    {"line", job.line}, {"output", job.output},
                    {"position", int(job.preview.cursor.load())}, {"duration", int(job.preview.frames())},
                    {"paused", job.preview.paused.load()}, {"peak", job.preview.peak.exchange(0)}
                }},
                {"position", static_cast<int>(transport.position.load())},
                {"duration", static_cast<int>(transport.songs.frames())}, {"error", error},
                {"line1Frames", static_cast<int>(transport.songs.line1.size() / 2)},
                {"line2Frames", static_cast<int>(transport.songs.line2.size() / 2)},
                {"extraFrames", frames}, {"extraPeaks", peaks},
                {"line1Peak", transport.line1Peak.exchange(0)},
                {"line2Peak", transport.line2Peak.exchange(0)},
                {"activeList", activeList}, {"activeSet", activeSet}
            });
        }

        void library() {
            if (!client || awaitingLibrary)
                return;
            QJsonObject data{
                {"type", "library"}, {"lists", lists}, {"devices", devices}, {"endpoint", endpoint},
                {"outputs", outputs},
                {"maxLines", maxLines},
                {"removed", removedCount}, {"live", removedLive.isEmpty() ? QJsonValue::Null : QJsonValue(removedLive)}
            };
            if (sendGraphs) {
                QJsonObject graphs;
                for (auto it = measurements.constBegin(); it != measurements.constEnd(); ++it)
                    graphs.insert(it.key(), it.value().toObject()["peaks"]);
                data["graphs"] = graphs;
                sendGraphs = false;
            }
            send(data);
            removedCount = 0;
        }

        void removeMissing(const QSet<QString> &missing) {
            for (int i = 0; i < lists.size(); ++i) {
                auto list = lists.at(i).toObject();
                QJsonArray sets;
                bool findNext = false;
                for (const auto &value: list["sets"].toArray()) {
                    const auto item = value.toObject();
                    const auto id = item["id"].toString();
                    if (!missing.contains(id)) {
                        if (findNext) {
                            nextAfterLive = id;
                            findNext = false;
                        }
                        sets.append(item);
                        continue;
                    }
                    if (i == 0)
                        ++removedCount;
                    if (list["id"] != activeList)
                        continue;
                    if (opened && id == activeSet)
                        removedLive = item;
                    if (opened && (id == activeSet || id == nextAfterLive)) {
                        nextAfterLive.clear();
                        findNext = true;
                    }
                }
                list["sets"] = sets;
                lists.replace(i, list);
            }
            if (!opened && missing.contains(activeSet))
                clearAudio();
            save();
        }

        void checkFiles() {
            if (scan.valid()) {
                if (scan.wait_for(std::chrono::seconds(0)) != std::future_status::ready)
                    return;
                auto result = scan.get();
                if (scannedLists == lists) {
                    const bool initial = awaitingLibrary;
                    awaitingLibrary = false;
                    for (const auto &path : measurements.keys()) {
                        if (!result.stamps.contains(path) ||
                            measurements.value(path).toObject()["stamp"] != result.stamps.value(path)) {
                            measurements.remove(path);
                            sendGraphs = true;
                        }
                    }
                    if (!result.missing.isEmpty())
                        removeMissing(result.missing);
                    else if (initial || sendGraphs)
                        library();
                    scanTicks = 15;
                }
                scannedLists = {};
            }
            if ((!client && !opened) || scanTicks-- > 0)
                return;
            scannedLists = lists;
            scan = std::async(std::launch::async, [data = scannedLists] {
                ScanResult result;
                auto &unavailable = result.missing;
                QHash<QString, bool> files;
                auto missing = [&](const QString &path) {
                    if (!files.contains(path)) {
                        // Permission errors and disconnected drives aren't proof of deletion.
                        WIN32_FILE_ATTRIBUTE_DATA info{};
                        const bool found = GetFileAttributesExW(QDir::toNativeSeparators(path).toStdWString().c_str(),
                                                               GetFileExInfoStandard, &info);
                        const auto reason = GetLastError();
                        if (found)
                            result.stamps.insert(path, stampOf(info));
                        const auto root = path.size() >= 3 && path[1] == ':'
                                              ? path.left(3)
                                              : QFileInfo(path).absolutePath();
                        const bool gone = !found &&
                                          (reason == ERROR_FILE_NOT_FOUND || reason == ERROR_PATH_NOT_FOUND) &&
                                          QDir(root).exists();
                        files.insert(
                            path, gone || (found && (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)));
                    }
                    return files.value(path);
                };
                for (const auto &list: data) {
                    for (const auto &value: list.toObject()["sets"].toArray()) {
                        const auto item = value.toObject();
                        const bool missingFirst = missing(item["line1"].toString());
                        if (missing(item["line2"].toString()) || missingFirst)
                            unavailable.insert(item["id"].toString());
                        for (const auto &path: item["extra"].toArray())
                            if (!path.toString().isEmpty() && missing(path.toString()))
                                unavailable.insert(item["id"].toString());
                    }
                }
                return result;
            });
        }

        bool save(bool notify = true) {
            QDir().mkpath(QFileInfo(settings).absolutePath());
            QSaveFile file(settings);
            const auto json = QJsonDocument(QJsonObject{
                {"lists", lists}, {"endpoint", endpoint}, {"outputs", outputs}, {"lineCount", lineCount()},
                {"measurements", measurements}
            }).toJson();
            const bool saved = file.open(QIODevice::WriteOnly) && file.write(json) == json.size() && file.commit();
            if (!saved)
                error = "Unable to save playlists. Check the OBS configuration folder.";
            if (notify)
                library();
            return saved;
        }

        void step(const int delta, const StartMode mode = StartMode::Queued) {
            const int li = findId(lists, activeList);
            if (li < 0)
                return;
            const auto sets = lists.at(li).toObject()["sets"].toArray();
            const int index = findId(sets, activeSet);
            if (const int next = index < 0 ? findId(sets, nextAfterLive) : index + delta; next >= 0 && next < sets.size())
                load(activeList, sets.at(next).toObject(), mode);
        }

        static QJsonObject withGain(QJsonObject item, const int line, double db) {
            auto gains = item["gains"].toArray();
            while (gains.size() <= line || gains.size() < 2)
                gains.append(0);
            gains.replace(line, std::clamp(db, -36., 12.));
            item["gains"] = gains;
            return item;
        }

        void balanceTick() {
            if (!job.busy()) {
                if (job.work.valid() && job.work.wait_for(std::chrono::seconds(0)) == std::future_status::ready)
                    job.work = {};
                return;
            }
            const int li = findId(lists, job.playlist);
            if (li < 0 || lists.at(li).toObject()["sets"].toArray().size() != job.sets.size() ||
                (!client && job.mode != "auto")) {
                stopTest();
                return;
            }
            if (job.listening) {
                if (!checkRoutes(true) || !ma_device_is_started(&device)) {
                    stopTest();
                    return;
                }
                if (job.preview.cursor.load() < job.preview.frames())
                    return;
                ma_device_uninit(&device);
                job.listening = false;
            }
            if (job.work.valid()) {
                if (job.work.wait_for(std::chrono::seconds(0)) != std::future_status::ready)
                    return;
                Analysis result;
                try {
                    result = job.work.get();
                } catch (const std::exception &e) {
                    error = QString::fromUtf8(e.what());
                    stopTest();
                    return;
                }
                const int i = job.index++ / lineCount();
                const auto analyzed = job.sets.at(i).toObject();
                QJsonArray peaks;
                for (const auto peak : result.peaks)
                    peaks.append(peak);
                if (!job.stamp.isEmpty())
                    measurements.insert(job.path, QJsonObject{{"stamp", job.stamp}, {"peaks", peaks}});
                send({{"type","analysis"}, {"id",analyzed["id"]}, {"line",job.line}, {"peaks",peaks}});
                if (job.mode == "auto") {
                    job.sets.replace(i, withGain(job.sets.at(i).toObject(), job.line, result.db));
                } else if (job.mode != "measure") {
                    if (!checkRoutes(true)) {
                        stopTest();
                        return;
                    }
                    job.preview.clip = std::move(result.clip);
                    job.preview.cursor = 0;
                    auto config = ma_device_config_init(ma_device_type_playback);
                    config.playback.pDeviceID = &endpoints[findId(devices, job.destination)];
                    config.playback.format = ma_format_f32;
                    config.playback.channels = 2;
                    config.sampleRate = rate;
                    config.wasapi.noAutoStreamRouting = MA_TRUE;
                    config.pUserData = &job.preview;
                    // Separate callback: never writes test samples to the OBS source.
                    config.dataCallback = [](ma_device *d, void *out, const void *, ma_uint32 frames) {
                        static_cast<PreviewTransport *>(d->pUserData)->render(static_cast<float *>(out), frames);
                    };
                    job.listening = ma_device_init(&context, &config, &device) == MA_SUCCESS;
                    if (!job.listening || ma_device_start(&device) != MA_SUCCESS) {
                        error = "Cannot start the selected test output.";
                        stopTest();
                    }
                    return;
                }
            }
            while (job.index < job.sets.size() * lineCount()) {
                job.line = job.index % lineCount();
                const auto item = job.sets.at(job.index / lineCount()).toObject();
                const auto path = job.line < 2
                                      ? item[job.line == 0 ? "line1" : "line2"].toString()
                                      : item["extra"].toArray().at(job.line - 2).toString();
                if ((!job.setId.isEmpty() && item["id"] != job.setId) ||
                    !(job.lines & (1 << job.line)) || path.isEmpty()) {
                    ++job.index;
                    continue;
                }
                const auto db = item["gains"].toArray().at(job.line).toDouble();
                const auto progress = job.setId.isEmpty() ?
                    QString("%1 / %2   ").arg(job.index / lineCount() + 1).arg(job.sets.size()) : QString{};
                job.label = progress + QString("Line %1   %2").arg(job.line + 1).arg(item["name"].toString());
                if (job.mode == "test" || job.mode == "loud" || job.mode == "quiet")
                    job.label = QString("Line %1 → Line %2 · %3").arg(job.line + 1).arg(job.output + 1)
                                    .arg(item["name"].toString());
                job.path = path;
                job.preview.gain = amplitude(db);
                job.work = std::async(std::launch::async, [this, path, mode = job.mode] {
                    job.stamp = fileStamp(path);
                    std::vector<float> samples;
                    decode(path.toStdWString(), samples, job.cancelled);
                    if (job.cancelled)
                        return Analysis{};
                    auto result = analyze(samples, mode == "loud" || mode == "quiet", mode == "quiet", 0.);
                    if (mode == "test")
                        result.clip = std::move(samples);
                    return result;
                });
                return;
            }
            if (job.mode == "auto") {
                auto list = lists.at(li).toObject();
                list["sets"] = job.sets;
                lists.replace(li, list);
                if (activeList == job.playlist)
                    applyGains(job.sets.at(findId(job.sets, activeSet)).toObject());
                if (save())
                    send({{"type","balanced"}});
            } else if (job.mode == "measure") {
                save(false);
            }
            stopTest();
        }

        void command(const QJsonObject &msg) {
            const auto op = msg["op"].toString();
            const auto listId = msg["playlist"].toString();
            const auto id = msg["id"].toString();
            const auto name = msg["name"].toString().trimmed().left(128);
            const int li = findId(lists, listId);
            const int line = msg["line"].toInt(-1);
            if (op == "previewSeek" || op == "previewPause") {
                if (!job.listening || job.setId != id || job.line != line || job.playlist != listId)
                    return;
                if (op == "previewPause")
                    job.preview.paused = !job.preview.paused.load();
                else
                    job.preview.cursor = std::clamp(msg["frame"].toInt(), 0, int(job.preview.frames()));
                return;
            }
            const bool previewGain = job.listening && op == "gain" && job.setId == id &&
                                     job.playlist == listId && job.line == line;
            if (job.busy() && op != "autoplay" && !previewGain) {
                if (op == "stopBalance" || op == "pause")
                    stopTest();
                else
                    error = "Stop the audio balancer first.";
                return;
            }
            if (op == "balance") {
                const auto mode = msg["mode"].toString();
                const int lines = msg["lines"].toInt();
                if (opened || pending.valid() || job.work.valid() || li < 0 || lines < 1 || lines >= (1 << lineCount())
                    ||
                    (mode != "auto" && mode != "measure" && mode != "quiet" && mode != "loud" && mode != "test"))
                    return;
                if (mode == "quiet" || mode == "loud" || mode == "test") {
                    const int output = msg["output"].toInt(1);
                    if (output < 1 || output >= lineCount() || id.isEmpty() || (lines & (lines - 1)))
                        return;
                    job.output = output;
                    job.destination = output == 1 ? endpoint : outputs.at(output - 2).toString();
                    if (!checkRoutes(true))
                        return;
                }
                const auto sets = lists.at(li).toObject()["sets"].toArray();
                if (msg.contains("id") && (id.isEmpty() || findId(sets,id)<0))
                    return;
                error.clear();
                job.playlist = listId;
                job.setId = id;
                job.sets = sets;
                job.index = 0;
                job.lines = lines;
                job.mode = mode;
                job.cancelled = false;
                balanceTick();
                return;
            }
            // Only explicit playback commands may replace a live set. A delayed
            // click-to-cue from the companion must never silence it.
            const bool live = opened || afterLoad != StartMode::Queued;
            if (live &&
                ((op == "select" && !msg["play"].toBool()) ||
                 (op == "deleteList" && listId == activeList) ||
                 ((op == "deleteSet" || op == "saveSet") && id == activeSet))) {
                error = "Pause playback before changing the live set.";
                return;
            }
            if ((op == "play" || op == "next" || op == "previous") && !id.isEmpty() && id != activeSet)
                return;
            if (op == "autoplay" && msg["enabled"].isBool()) {
                autoplay = msg["enabled"].toBool();
                if (!autoplay && afterLoad == StartMode::Automatic)
                    afterLoad = StartMode::Queued;
            } else if (op == "refresh" && !opened) {
                error.clear();
                refreshOutputs();
                library();
            } else if (op == "addLine" && !opened && !pending.valid() && lineCount() < maxLines) {
                outputs.append(QString{});
                error.clear();
                save();
            } else if (op == "removeLine" && !opened && !pending.valid() && lineCount() > 2) {
                const auto last = outputs.size() - 1;
                for (const auto &value: lists.first().toObject()["sets"].toArray()) {
                    if (!value.toObject()["extra"].toArray().at(last).toString().isEmpty()) {
                        error = QString("Clear the files on Line %1 before removing it.").arg(lineCount());
                        return;
                    }
                }
                outputs.removeLast();
                error.clear();
                save();
            } else if (op == "device" && !opened && !pending.valid()) {
                const int output = msg["output"].toInt(1);
                if (output < 1 || output >= lineCount() || (findId(devices, id) < 0 && !(output > 1 && id.isEmpty())))
                    return;
                if (output == 1)
                    endpoint = id;
                else
                    outputs.replace(output - 2, id);
                error.clear();
                save();
            } else if (op == "play") {
                start();
            } else if (op == "pause") {
                stop();
            } else if (op == "next" || op == "previous") {
                step(op == "next" ? 1 : -1, live ? StartMode::Explicit : StartMode::Queued);
            } else if (op == "seek" && activeSet == id && transport.songs.frames()) {
                const bool resume = opened;
                stop();
                transport.position = std::clamp(msg["frame"].toInt(), 0, static_cast<int>(transport.songs.frames()));
                if (resume && transport.position < transport.songs.frames())
                    start();
            } else if (op == "addList" && !name.isEmpty()) {
                lists.append(QJsonObject{{"name", name}, {"id", uuid()}, {"sets", QJsonArray{}}});
                save();
            } else if (li >= 0) {
                auto list = lists.at(li).toObject();
                auto sets = list["sets"].toArray();
                const int i = findId(sets, id);
                if (li == 0 && (op == "deleteList" || op == "renameList"))
                    return;
                if (op == "deleteList" && lists.size() > 1) {
                    if (activeList == listId)
                        clearAudio();
                    lists.removeAt(li);
                    save();
                    return;
                }
                if (op == "gain" && i >= 0 && line >= 0 && line < lineCount() && msg["db"].isDouble()) {
                    const auto item = withGain(sets.at(i).toObject(), line, msg["db"].toDouble());
                    if (previewGain)
                        job.preview.gain = amplitude(msg["db"].toDouble());
                    sets.replace(i, item);
                    if (listId == activeList && activeSet == id)
                        applyGains(item);
                } else if (op == "include" && li > 0 && i < 0) {
                    const auto all = lists.first().toObject()["sets"].toArray();
                    const int index = findId(all, id);
                    if (index < 0)
                        return;
                    auto item = all.at(index).toObject();
                    item.remove("gains");
                    sets.append(item);
                } else if (op == "renameList" && !name.isEmpty()) {
                    list["name"] = name;
                } else if (op == "select" && i >= 0) {
                    if (listId == activeList && id == activeSet && !msg["play"].toBool() && (
                            pending.valid() || transport.songs.frames()))
                        return;
                    load(listId, sets.at(i).toObject(), msg["play"].toBool() ? StartMode::Explicit : StartMode::Queued);
                    return;
                } else if (op == "saveSet" && !name.isEmpty() && (id.isEmpty() || i >= 0)) {
                    const QFileInfo a(msg["line1"].toString()), b(msg["line2"].toString());
                    auto extra = msg["extra"].toArray();
                    if (extra.isEmpty() && msg.contains("line3"))
                        extra.append(msg["line3"].toString());
                    if (extra.size() > outputs.size())
                        return;
                    for (int n = 0; n < extra.size(); ++n) {
                        const auto path = extra.at(n).toString();
                        if (!path.isEmpty() && !QFileInfo(path).isFile()) {
                            error = QString("Choose an accessible file for Line %1 or clear it.").arg(n + 3);
                            return;
                        }
                        extra.replace(n, path.isEmpty() ? QString{} : QFileInfo(path).absoluteFilePath());
                    }
                    while (!extra.isEmpty() && extra.last().toString().isEmpty())
                        extra.removeLast();
                    if (!a.isFile() || !b.isFile() || a == b) {
                        error = "Choose two different, accessible files for Line 1 and Line 2.";
                        return;
                    }
                    QJsonObject item{
                        {"name", name}, {"id", i < 0 ? uuid() : id},
                        {"line1", a.absoluteFilePath()}, {"line2", b.absoluteFilePath()},
                        {"extra", extra},
                        {"lyrics", msg["lyrics"].toString()}
                    };
                    const auto old = sets.at(i).toObject();
                    // Metadata is shared; each playlist owns its own line trims.
                    for (int k = 0; k < lists.size(); ++k) {
                        if (k == li)
                            continue;
                        auto other = lists.at(k).toObject();
                        auto members = other["sets"].toArray();
                        const int j = findId(members, item["id"].toString());
                        if (j >= 0) {
                            auto copy = item;
                            copy["gains"] = members.at(j).toObject().value("gains").toArray();
                            members.replace(j, copy);
                        } else if (k == 0) {
                            members.append(item);
                        } else {
                            continue;
                        }
                        other["sets"] = members;
                        lists.replace(k, other);
                    }
                    item["gains"] = old["gains"].toArray();
                    if (i < 0)
                        sets.append(item);
                    else
                        sets.replace(i, item);
                    if (activeSet.isEmpty() || (i >= 0 && activeSet == id &&
                                                (old["line1"] != item["line1"] || old["line2"] != item["line2"] ||
                                                 old["extra"].toArray() != extra))) {
                        if (!activeSet.isEmpty() && activeList != listId) {
                            const auto members = lists.at(findId(lists, activeList)).toObject()["sets"].toArray();
                            load(activeList, members.at(findId(members, id)).toObject());
                        } else
                            load(listId, item);
                    }
                } else if (op == "deleteSet" && i >= 0) {
                    if (activeSet == id && (li == 0 || activeList == listId))
                        clearAudio();
                    if (li == 0) {
                        for (int k = 1; k < lists.size(); ++k) {
                            auto other = lists.at(k).toObject();
                            auto members = other["sets"].toArray();
                            const auto j = findId(members, id);
                            if (j >= 0) {
                                members.removeAt(j);
                                other["sets"] = members;
                                lists.replace(k, other);
                            }
                        }
                    }
                    sets.removeAt(i);
                } else if (op == "move" && i >= 0) {
                    int j;
                    if (msg.contains("target")) {
                        // Resolve both IDs against the current order, never a filtered row index.
                        j = findId(sets, msg["target"].toString());
                    } else {
                        const int delta = msg["delta"].toInt();
                        if (delta != 1 && delta != -1)
                            return;
                        j = i + delta;
                    }
                    if (j < 0 || j >= sets.size() || j == i)
                        return;
                    const auto item = sets.takeAt(i);
                    sets.insert(j, item);
                } else {
                    return;
                }
                list["sets"] = sets;
                lists.replace(li, list);
                save();
            }
        }

    public:
        void trackEnded() {
            stop();
            step(1, autoplay ? StartMode::Automatic : StartMode::Queued);
        }

    private:
        void tick() {
            checkFiles();
            balanceTick();
            if (pending.valid() && pending.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
                try {
                    transport.songs = pending.get();
                    const auto mode = afterLoad;
                    afterLoad = StartMode::Queued;
                    if (mode != StartMode::Queued)
                        start();
                } catch (const std::exception &e) {
                    stop(QString::fromUtf8(e.what()));
                }
            }
            if (opened && checkRoutes()) {
                if (transport.position >= transport.songs.frames()) {
                    trackEnded();
                } else if (!ma_device_is_started(&device) || std::any_of(secondary.begin(), secondary.end(),
                                                                         [](const auto &out) {
                                                                             return out && !ma_device_is_started(
                                                                                     &out->device);
                                                                         }))
                    stop("Output device disconnected.");
            }
            snapshot();
        }

        void accept() {
            auto *socket = server.nextPendingConnection();
            if (!socket)
                return;
            connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
            // Windows can deliver the next connection before the old pipe's disconnect event.
            if (client)
                client->abort();
            client = socket;
            connect(socket, &QLocalSocket::readyRead, this, [this, socket] {
                if (socket != client)
                    return;
                while (socket->canReadLine()) {
                    command(QJsonDocument::fromJson(socket->readLine()).object());
                    snapshot();
                }
                if (socket->bytesAvailable() > 65536)
                    socket->abort();
            });
            awaitingLibrary = true;
            sendGraphs = true;
            scanTicks = 0;
            checkFiles();
            snapshot();
        }

    public:
        Controller(QString app, QString file) : executable(std::move(app)), settings(std::move(file)) {
            if (QFile saved(settings); saved.open(QIODevice::ReadOnly)) {
                const auto json = QJsonDocument::fromJson(saved.readAll()).object();
                lists = json["lists"].toArray();
                measurements = json["measurements"].toObject();
                endpoint = json["endpoint"].toString();
                outputs = json["outputs"].toArray();
                if (outputs.isEmpty() && !json["endpoint2"].toString().isEmpty())
                    outputs.append(json["endpoint2"].toString());
                // Older builds added an empty third line even when it was never used.
                if (!json.contains("lineCount") && outputs.size() == 1 && outputs.first().toString().isEmpty())
                    outputs = {};
                while (outputs.size() > maxLines - 2)
                    outputs.removeLast();
                for (int i = 0; i < lists.size(); ++i) {
                    auto list = lists.at(i).toObject();
                    auto sets = list["sets"].toArray();
                    for (int j = 0; j < sets.size(); ++j) {
                        auto item = sets.at(j).toObject();
                        if (item.contains("line3")) {
                            const auto path = item.take("line3").toString();
                            if (!path.isEmpty())
                                item["extra"] = QJsonArray{path};
                            sets.replace(j, item);
                        }
                        const auto paths = item["extra"].toArray();
                        while (outputs.size() < paths.size() && outputs.size() < maxLines - 2)
                            outputs.append(QString{});
                    }
                    list["sets"] = sets;
                    lists.replace(i, list);
                }
            }
            if (findId(lists, "master") < 0) {
                QJsonArray all;
                for (const auto &list: lists)
                    for (const auto &set: list.toObject()["sets"].toArray())
                        all.append(set);
                lists.prepend(QJsonObject{{"id", "master"}, {"name", "Masterlist"}, {"sets", all}});
            }
            constexpr ma_backend backend = ma_backend_wasapi;
            initialized = ma_context_init(&backend, 1, nullptr, &context) == MA_SUCCESS;
            refreshOutputs();
            server.setSocketOptions(QLocalServer::UserAccessOption);
            connect(&server, &QLocalServer::newConnection, this, &Controller::accept);
            if (!server.listen("StarSplitter-" + uuid()))
                blog(LOG_ERROR, "[StarSplitter] Named pipe failed");
            connect(&timer, &QTimer::timeout, this, &Controller::tick);
            timer.start(100);
        }

        QString name() const { return server.serverName(); }

        void show() {
            if (window.state() != QProcess::NotRunning) {
                AllowSetForegroundWindow(static_cast<DWORD>(window.processId()));
                send({{"type", "activate"}});
                return;
            }
            if (executable.isEmpty() || !server.isListening()) {
                MessageBoxW(nullptr, L"StarSplitter.exe or the named pipe is unavailable. Reinstall the plugin data.",
                            L"StarSplitter", MB_ICONERROR);
                return;
            }
            const QFileInfo file(executable);
            window.setWorkingDirectory(file.absolutePath());
            window.start(file.absoluteFilePath(), QStringList{name()});
            if (!window.waitForStarted(2000))
                blog(LOG_ERROR, "[StarSplitter] Cannot start companion: %s", qUtf8Printable(window.errorString()));
        }

        void halt() {
            stopTest();
            stop();
        }

        ~Controller() override {
            cancel = true;
            timer.stop();
            halt();
            server.close();
            if (client)
                client->abort();
            if (window.state() != QProcess::NotRunning && !window.waitForFinished(1500)) {
                window.kill();
                window.waitForFinished(1000);
            }
            if (pending.valid())
                pending.wait();
            if (initialized)
                ma_context_uninit(&context);
        }
    };

    std::unique_ptr<Controller> controller;
    bool frontendAttached = false;

    void frontendEvent(obs_frontend_event event, void *) {
        if (event == OBS_FRONTEND_EVENT_EXIT)
            controller.reset();
        else if (controller && (event == OBS_FRONTEND_EVENT_SCENE_COLLECTION_CHANGING ||
                                event == OBS_FRONTEND_EVENT_SCRIPTING_SHUTDOWN))
            controller->halt();
    }
} // namespace

QString splitter::pipeName() {
    return controller ? controller->name() : QString{};
}

#ifdef STARSPLITTER_TEST
void splitter::simulateTrackEnd() {
    controller->trackEnded();
}
#endif

void splitter::installController(const QString &executable, const QString &settings) {
    controller = std::make_unique<Controller>(executable, settings);
    if (!executable.isNull()) {
        obs_frontend_add_tools_menu_item("StarSplitter", [](void *) {
            if (controller)
                controller->show();
        }, nullptr);
        obs_frontend_add_event_callback(frontendEvent, nullptr);
        frontendAttached = true;
    }
}

void splitter::shutdownController() {
    if (frontendAttached) {
        obs_frontend_remove_event_callback(frontendEvent, nullptr);
        frontendAttached = false;
    }
    controller.reset();
}
