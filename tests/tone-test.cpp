#include "playback.hpp"
#include <array>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <filesystem>
#include <thread>
#include <QCoreApplication>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QTemporaryDir>
#include "controller.hpp"
using namespace splitter;
using namespace std::chrono_literals;
namespace {
constexpr double tau = 6.283185307179586;
using Stereo = std::array<std::vector<float>, 2>;
std::array<Stereo, MAX_AUDIO_MIXES> tracks;
std::vector<float> received;

void captureSource(void *, obs_source_t *, const audio_data *audio, bool)
{
	const auto *pcm = reinterpret_cast<const float *>(audio->data[0]);
	received.insert(received.end(), pcm, pcm + audio->frames);
}

float tone(size_t frame, int frequency)
{
	return static_cast<float>(0.2 * std::sin(tau * frequency * frame / rate));
}

bool writeTone(const char *path, int first, int second)
{
	const auto config = ma_encoder_config_init(ma_encoding_format_wav, ma_format_f32, 2, rate);
	ma_encoder encoder{};
	if (ma_encoder_init_file(path, &config, &encoder) != MA_SUCCESS)
		return false;
	std::vector<float> pcm(rate * 6);
	for (size_t i = 0; i < pcm.size() / 2; ++i)
		pcm[2 * i] = pcm[2 * i + 1] = tone(i, i < rate * 2 ? first : second);
	auto result = ma_encoder_write_pcm_frames(&encoder, pcm.data(), pcm.size() / 2, nullptr);
	ma_encoder_uninit(&encoder);
	return result == MA_SUCCESS;
}

void capture(void *, size_t mix, audio_data *audio)
{
	for (size_t channel = 0; channel < 2; ++channel) {
		auto *samples = reinterpret_cast<float *>(audio->data[channel]);
		auto &pcm = tracks[mix][channel];
		pcm.insert(pcm.end(), samples, samples + audio->frames);
	}
}

// Measure the strongest 100 ms window so a brief Line 2 leak also fails the test.
double peak(const std::vector<float> &pcm, int hz)
{
	double maximum = 0;
	constexpr size_t window = rate / 10;
	for (size_t start = 0; start + window <= pcm.size(); start += window / 2) {
		double x = 0, y = 0;
		for (size_t i = 0; i < window; ++i) {
			const auto phase = tau * hz * i / rate;
			x += pcm[start + i] * std::cos(phase);
			y += pcm[start + i] * std::sin(phase);
		}
		maximum = std::max(maximum, 2 * std::hypot(x, y) / window);
	}
	return maximum;
}
} // namespace

int main(int argc, char **argv)
{
	if (!writeTone("test-line1.wav", 440, 660) || !writeTone("test-line2.wav", 1100, 1540))
		return 1;
	Transport transport;
	transport.songs.load(L"test-line1.wav", L"test-line2.wav", false);
	const auto files = QString::fromStdWString(std::filesystem::current_path().wstring());
	bool formatsOk = true;
	for (const auto *name : {"test-aac.m4a", "test-lossless.m4a", "test-line2.aac", "test-line2.wma"}) {
		if (!std::filesystem::exists(name))
			continue;
		try {
			Songs pair;
			pair.load(L"test-line1.wav", std::filesystem::absolute(name).wstring(), false);
			const auto frames = pair.line2.size() / 2;
			bool valid = frames > rate * 2.9 && frames < rate * 3.1;
			for (size_t channel = 0; channel < 2; ++channel) {
				std::vector<float> pcm;
				for (size_t i = channel; i < pair.line2.size(); i += 2)
					pcm.push_back(pair.line2[i]);
				valid &= peak(pcm, 1100) > 0.1 && peak(pcm, 1540) > 0.1;
			}
			printf("%s: %zu frames %s\n", name, frames, valid ? "OK" : "FAILED");
			formatsOk &= valid;
		} catch (const std::exception &error) {
			printf("%s: %s\n", name, error.what());
			formatsOk = false;
		}
	}
	if (!formatsOk)
		return 7;
	if (argc == 2)
		std::filesystem::current_path(argv[1]);
	QCoreApplication::addLibraryPath(QString::fromStdWString(std::filesystem::current_path().wstring()));
	QCoreApplication app(argc, argv);
	if (!obs_startup("en-US", nullptr, nullptr))
		return 2;
	obs_audio_info audio{rate, SPEAKERS_STEREO};
	obs_video_info video{};
	const auto graphics = (std::filesystem::current_path() / "libobs-d3d11.dll").generic_string();
	video.graphics_module = graphics.c_str();
	video.fps_num = 30;
	video.fps_den = 1;
	video.base_width = video.output_width = 320;
	video.base_height = video.output_height = 180;
	video.output_format = VIDEO_FORMAT_NV12;
	video.colorspace = VIDEO_CS_709;
	video.range = VIDEO_RANGE_PARTIAL;
	if (!obs_reset_audio(&audio) || obs_reset_video(&video) != OBS_VIDEO_SUCCESS)
		return 3;
	registerSource();
	{
		QTemporaryDir dir;
		const auto path = dir.filePath("playlists.json");
		installController({}, path);
		QLocalSocket socket;
		auto read = [&](const char *type = "library", int minDuration = 0) {
			const auto end = std::chrono::steady_clock::now() + 3s;
			while (std::chrono::steady_clock::now() < end) {
				QCoreApplication::processEvents();
				while (socket.canReadLine()) {
					auto data = QJsonDocument::fromJson(socket.readLine()).object();
					if (data["type"] == type && data["duration"].toInt() >= minDuration)
						return data;
				}
				std::this_thread::sleep_for(1ms);
			}
			return QJsonObject{};
		};
		socket.connectToServer(pipeName());
		if (const auto library = read(); library["devices"].toArray().isEmpty())
			return 6;
		socket.write("{\"op\":\"addList\",\"name\":\"Encore\"}\n");
		const auto playlists = read()["lists"].toArray();
		if (playlists.size() != 2)
			return 8;
		const auto playlist = playlists.at(1).toObject()["id"].toString();
		auto request = [&](QJsonObject cmd) {
			cmd["playlist"] = playlist;
			socket.write(QJsonDocument(cmd).toJson(QJsonDocument::Compact) + '\n');
		};
		for (const auto *title : {"First", "Second"}) {
			request({{"op", "saveSet"}, {"name", title}, {"line1", files + "/test-line1.wav"},
				 {"line2", files + "/test-line2.wav"}, {"lyrics", files + "/demo.lrc"}});
			if (read().isEmpty())
				return 10;
		}
		const auto loaded = read("state", 1);
		const auto active = loaded["activeSet"].toString();
		if (active.isEmpty() || loaded["duration"].toInt() != 3 * rate || loaded["autoplay"].toBool(true))
			return 11;
		request({{"op", "move"}, {"id", active}, {"delta", 1}});
		if (read()["lists"].toArray().at(1).toObject()["sets"].toArray().at(1).toObject()["id"] != active)
			return 12;
		request({{"op", "seek"}, {"id", active}, {"frame", 96137}});
		request({{"op", "autoplay"}, {"enabled", true}});
		request({{"op", "refresh"}});
		if (read().isEmpty())
			return 13;
		socket.abort();
		app.processEvents();
		socket.connectToServer(pipeName());
		if (read().isEmpty())
			return 14;
		const auto restored = read("state");
		if (restored["position"].toInt() != 96137 || restored["activeSet"] != active ||
		    !restored["autoplay"].toBool() || restored["playing"].toBool())
			return 15;
		request({{"op", "previous"}, {"id", active}});
		const auto previous = read("state", 1);
		if (previous.isEmpty() || previous["activeSet"] == active || previous["playing"].toBool() ||
		    previous["position"].toInt() != 0 || !previous["error"].toString().isEmpty())
			return 16;
		request({{"op", "next"}, {"id", previous["activeSet"]}});
		const auto cued = read("state", 1);
		if (cued["activeSet"] != active || cued["playing"].toBool() || cued["position"].toInt() != 0 ||
		    !cued["error"].toString().isEmpty())
			return 17;
		// No endpoint is selected: only an actual start attempt triggers the routing guard.
		request({{"op", "previous"}, {"id", active}});
		if (read("state", 1)["activeSet"] != previous["activeSet"])
			return 24;
		simulateTrackEnd();
		const auto advanced = read("state", 1);
		if (advanced["activeSet"] != active || advanced["error"] != "Select a headphone device first.")
			return 25;
		request({{"op", "autoplay"}, {"enabled", false}});
		request({{"op", "previous"}, {"id", active}});
		read("state", 1);
		if (read("state", 1)["activeSet"] != previous["activeSet"])
			return 26;
		simulateTrackEnd();
		const auto silent = read("state", 1);
		if (silent["activeSet"] != active || silent["playing"].toBool() || !silent["error"].toString().isEmpty())
			return 27;
		request({{"op", "autoplay"}, {"enabled", true}});
		if (!read("state")["autoplay"].toBool())
			return 28;
		socket.abort();
		shutdownController();
		installController({}, path);
		socket.connectToServer(pipeName());
		const auto saved = read()["lists"].toArray().at(1).toObject();
		if (read("state")["autoplay"].toBool(true))
			return 23;
		if (saved["name"] != "Encore" || saved["sets"].toArray().at(0).toObject()["name"] != "Second" ||
		    saved["sets"].toArray().at(0).toObject()["lyrics"] != files + "/demo.lrc")
			return 9;
		const auto temporary = dir.filePath("temporary.wav");
		if (!QFile::copy(files + "/test-line1.wav", temporary))
			return 18;
		request({{"op", "saveSet"}, {"name", "Temporary"}, {"line1", temporary},
			 {"line2", files + "/test-line2.wav"}});
		const auto added = read()["lists"].toArray().at(1).toObject()["sets"].toArray();
		if (added.size() != 3 || read("state", 1).isEmpty() || !QFile::remove(temporary))
			return 19;
		const auto updated = read();
		if (updated["lists"].toArray().at(1).toObject() != saved ||
		    updated["removed"].toInt() != 1 ||
		    !read("state")["activeSet"].toString().isEmpty())
			return 20;
		socket.abort();
		shutdownController();
		if (!QFile::copy(files + "/test-line1.wav", temporary))
			return 21;
		installController({}, path);
		socket.connectToServer(pipeName());
		const auto restarted = read();
		if (restarted["removed"].toInt() != 0 || restarted["lists"].toArray().at(1).toObject() != saved)
			return 22;
		socket.abort();
		shutdownController();
		printf("Named pipe, reordering, reconnect and permanent removal of missing sets OK\n");
	}
	auto *source = obs_source_create(sourceId, "Tone test", nullptr, nullptr);
	obs_source_set_audio_mixers(source, 0x3f);
	obs_set_output_source(1, source);
	transport.source = source;
	for (size_t i = 0; i < tracks.size(); ++i)
		if (!audio_output_connect(obs_get_audio(), i, nullptr, capture, nullptr))
			return 4;

	obs_source_add_audio_capture_callback(source, captureSource, nullptr);
	bool ok = !monitoring(source);
	for (size_t start : {0u, rate * 2 + 137u}) {
		received.clear();
		transport.position = start;
		auto deadline = std::chrono::steady_clock::now();
		for (size_t n = 0; n < 65; ++n) {
			float output[960]{};
			transport.render(output, 480);
			for (size_t i = 0; i < 480; ++i) {
				const auto frame = start + n * 480 + i;
				ok &= std::abs(output[i * 2] - tone(frame, start ? 1540 : 1100)) < 0.00001f;
				ok &= output[i * 2] == output[i * 2 + 1];
			}
			deadline += 10ms;
			std::this_thread::sleep_until(deadline);
		}
		std::this_thread::sleep_for(250ms);
		ok &= transport.position == start + 65 * 480;
		ok &= std::abs(transport.line1Peak.exchange(0) - 0.2f) < 0.0001f;
		ok &= std::abs(transport.line2Peak.exchange(0) - 0.2f) < 0.0001f;
		ok &= received.size() == 65 * 480;
		for (size_t i = 0; i < received.size(); ++i)
			ok &= std::abs(received[i] - tone(start + i, start ? 660 : 440)) < 0.00001f;
		printf("Frame %zu: source and headphones %s\n", start, ok ? "aligned" : "FAILED");
	}
	obs_source_remove_audio_capture_callback(source, captureSource, nullptr);
	std::this_thread::sleep_for(300ms);
	for (size_t i = 0; i < tracks.size(); ++i) {
		audio_output_disconnect(obs_get_audio(), i, capture, nullptr);
		for (const auto &samples : tracks[i]) {
			const double before = peak(samples, 440), after = peak(samples, 660);
			const double leak = std::max(peak(samples, 1100), peak(samples, 1540));
			printf("Mix %zu: before %.5f after %.5f Line 2 %.5f\n", i + 1, before, after, leak);
			ok &= before > 0.15 && after > 0.15 && leak < 0.005;
		}
	}
	obs_set_output_source(1, nullptr);
	obs_source_release(source);
	obs_shutdown();
	return ok ? 0 : 5;
}
