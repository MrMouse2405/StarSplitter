#include "playback.hpp"
#include "controller.hpp"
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
        QString endpoint;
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
            if (strcmp(id, "wasapi_output_capture") == 0) {
                auto *settings = obs_source_get_settings(source);
                auto output = QString::fromUtf8(obs_data_get_string(settings, "device_id"));
                obs_data_release(settings);
                if (output.isEmpty() || output.compare("default", Qt::CaseInsensitive) == 0)
                    output = defaultEndpoint();
                if (output.isEmpty() || output.compare(routes.endpoint, Qt::CaseInsensitive) == 0)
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
        std::future<QSet<QString>> scan;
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
                devices.append(QJsonObject{{"id", QString::fromWCharArray(available[i].id.wasapi)},
                                           {"name", QString::fromUtf8(available[i].name)}});
            }
        }

        void stop(const QString &message = {}) {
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

        void load(QString list, const QJsonObject &item, StartMode mode = StartMode::Queued) {
            clearAudio();
            activeList = list;
            activeSet = item["id"].toString();
            afterLoad = mode;
            pending = std::async(std::launch::async, [this, line1 = item["line1"].toString().toStdWString(),
                                                      line2 = item["line2"].toString().toStdWString()] {
                Songs songs;
                songs.load(line1, line2, cancel);
                return songs;
            });
        }

        bool checkRoutes() {
            const auto index = findId(devices, endpoint);
            if (index < 0) {
                stop("Select a headphone device first.");
                return false;
            }
            Routes routes;
            routes.endpoint = QString::fromWCharArray(endpoints[index].wasapi);
            obs_enum_sources(Routes::inspect, &routes);
            if (!routes.conflict.isEmpty()) {
                stop("Headphones captured by “" + routes.conflict + "”. Disable that capture or change its device.");
                return false;
            }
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
            opened = ma_device_init(&context, &config, &device) == MA_SUCCESS;
            if (!opened || ma_device_start(&device) != MA_SUCCESS) {
                stop("Cannot start headphones. Refresh and select an available device.");
                return;
            }
            error.clear();
        }

        void send(const QJsonObject &data) {
            if (client && client->state() == QLocalSocket::ConnectedState && client->bytesToWrite() < 1024 * 1024)
                client->write(QJsonDocument(data).toJson(QJsonDocument::Compact) + '\n');
        }

        void snapshot() {
            // A fully decoded live set can finish even if its files disappear.
            if (!opened && !removedLive.isEmpty())
                clearAudio();
            if (!client || awaitingLibrary)
                return;
            send({{"type", "state"}, {"playing", opened}, {"loading", pending.valid()},
                  {"autoplay", autoplay},
                  {"position", static_cast<int>(transport.position.load())},
                  {"duration", static_cast<int>(transport.songs.frames())}, {"error", error},
                  {"line1Frames", static_cast<int>(transport.songs.line1.size() / 2)},
                  {"line2Frames", static_cast<int>(transport.songs.line2.size() / 2)},
                  {"line1Peak", transport.line1Peak.exchange(0)},
                  {"line2Peak", transport.line2Peak.exchange(0)},
                  {"activeList", activeList}, {"activeSet", activeSet}});
        }

        void library() {
            if (!client || awaitingLibrary)
                return;
            send({{"type", "library"}, {"lists", lists}, {"devices", devices}, {"endpoint", endpoint},
                  {"removed", removedCount}, {"live", removedLive.isEmpty() ? QJsonValue::Null : QJsonValue(removedLive)}});
            removedCount = 0;
        }

        void removeMissing(const QSet<QString> &missing) {
            for (int i = 0; i < lists.size(); ++i) {
                auto list = lists.at(i).toObject();
                QJsonArray sets;
                bool findNext = false;
                for (const auto &value : list["sets"].toArray()) {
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
                    ++removedCount;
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
                    if (!result.isEmpty())
                        removeMissing(result);
                    else if (initial)
                        library();
                    scanTicks = 15;
                }
                scannedLists = {};
            }
            if ((!client && !opened) || scanTicks-- > 0)
                return;
            scannedLists = lists;
            scan = std::async(std::launch::async, [data = scannedLists] {
                QSet<QString> unavailable;
                QHash<QString, bool> files;
                auto missing = [&](const QString &path) {
                    if (!files.contains(path)) {
                        // Permission errors and disconnected drives aren't proof of deletion.
                        const auto attrs = GetFileAttributesW(QDir::toNativeSeparators(path).toStdWString().c_str());
                        const auto reason = GetLastError();
                        const auto root = path.size() >= 3 && path[1] == ':' ? path.left(3) : QFileInfo(path).absolutePath();
                        const bool gone = attrs == INVALID_FILE_ATTRIBUTES &&
                            (reason == ERROR_FILE_NOT_FOUND || reason == ERROR_PATH_NOT_FOUND) &&
                            QDir(root).exists();
                        files.insert(path, gone || (attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY)));
                    }
                    return files.value(path);
                };
                for (const auto &list : data) {
                    for (const auto &value : list.toObject()["sets"].toArray()) {
                        const auto item = value.toObject();
                        if (missing(item["line1"].toString()) || missing(item["line2"].toString()))
                            unavailable.insert(item["id"].toString());
                    }
                }
                return unavailable;
            });
        }

        void save() {
            QDir().mkpath(QFileInfo(settings).absolutePath());
            QSaveFile file(settings);
            const auto json = QJsonDocument(QJsonObject{{"lists", lists}, {"endpoint", endpoint}}).toJson();
            if (!file.open(QIODevice::WriteOnly) || file.write(json) != json.size() || !file.commit())
                error = "Unable to save playlists. Check the OBS configuration folder.";
            library();
        }

        void step(int delta, StartMode mode = StartMode::Queued) {
            const int li = findId(lists, activeList);
            if (li < 0)
                return;
            const auto sets = lists.at(li).toObject()["sets"].toArray();
            const int index = findId(sets, activeSet);
            const int next = index < 0 ? findId(sets, nextAfterLive) : index + delta;
            if (next >= 0 && next < sets.size())
                load(activeList, sets.at(next).toObject(), mode);
        }

        void command(const QJsonObject &msg) {
            const auto op = msg["op"].toString();
            const auto listId = msg["playlist"].toString();
            const auto id = msg["id"].toString();
            const auto name = msg["name"].toString().trimmed().left(128);
            const int li = findId(lists, listId);
            // The controller, not the UI's last snapshot, owns the live guard.
            if ((opened || afterLoad != StartMode::Queued) &&
                (op == "select" || op == "next" || op == "previous" ||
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
            } else if (op == "device" && !opened && findId(devices, id) >= 0) {
                endpoint = id;
                error.clear();
                save();
            } else if (op == "play") {
                start();
            } else if (op == "pause") {
                stop();
            } else if (op == "next" || op == "previous") {
                step(op == "next" ? 1 : -1);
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
                if (op == "deleteList" && lists.size() > 1) {
                    if (activeList == listId)
                        clearAudio();
                    lists.removeAt(li);
                    save();
                    return;
                }
                if (op == "renameList" && !name.isEmpty()) {
                    list["name"] = name;
                } else if (op == "select" && i >= 0) {
                    if (id == activeSet && !msg["play"].toBool() && (pending.valid() || transport.songs.frames()))
                        return;
                    load(listId, sets.at(i).toObject(), msg["play"].toBool() ? StartMode::Explicit : StartMode::Queued);
                    return;
                } else if (op == "saveSet" && !name.isEmpty() && (id.isEmpty() || i >= 0)) {
                    const QFileInfo a(msg["line1"].toString()), b(msg["line2"].toString());
                    if (!a.isFile() || !b.isFile() || a == b) {
                        error = "Choose two different, accessible files for Line 1 and Line 2.";
                        return;
                    }
                    QJsonObject item{{"name", name}, {"id", i < 0 ? uuid() : id},
                                     {"line1", a.absoluteFilePath()}, {"line2", b.absoluteFilePath()},
                                     {"lyrics", msg["lyrics"].toString()}};
                    const auto old = sets.at(i).toObject();
                    if (i < 0)
                        sets.append(item);
                    else
                        sets.replace(i, item);
                    if (activeSet.isEmpty() || (i >= 0 && activeSet == id &&
                        (old["line1"] != item["line1"] || old["line2"] != item["line2"])))
                        load(listId, item);
                } else if (op == "deleteSet" && i >= 0) {
                    if (activeSet == id)
                        clearAudio();
                    sets.removeAt(i);
                } else if (op == "move" && i >= 0) {
                    const int delta = msg["delta"].toInt();
                    if (delta != 1 && delta != -1)
                        return;
                    const int j = i + delta;
                    if (j < 0 || j >= sets.size())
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
                } else if (!ma_device_is_started(&device))
                    stop("Headphones disconnected.");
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
            scanTicks = 0;
            checkFiles();
            snapshot();
        }

    public:
        Controller(const QString &app, const QString &file) : executable(app), settings(file) {
            QFile saved(settings);
            if (saved.open(QIODevice::ReadOnly)) {
                const auto json = QJsonDocument::fromJson(saved.readAll()).object();
                lists = json["lists"].toArray();
                endpoint = json["endpoint"].toString();
            }
            if (lists.isEmpty())
                lists.append(QJsonObject{{"name", "My Playlist"}, {"id", uuid()}, {"sets", QJsonArray{}}});
            const ma_backend backend = ma_backend_wasapi;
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

        void halt() { stop(); }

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
