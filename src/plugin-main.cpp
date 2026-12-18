#include <obs-module.h>
#include "playback.hpp"

#include "controller.hpp"

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE(PLUGIN_NAME, "en-US")
OBS_MODULE_AUTHOR("MrMouse2405")

const char *obs_module_name() {
    return "StarSplitter";
}

const char *obs_module_description() {
    return obs_module_text("Plugin.Description");
}

bool obs_module_load() {
    splitter::registerSource();
    auto *settings = obs_module_config_path("playlists.json");
    auto *app = obs_module_file("app/StarSplitter.exe");
    splitter::installController(QString::fromUtf8(app ? app : ""), QString::fromUtf8(settings));
    bfree(app);
    bfree(settings);
    blog(LOG_INFO, "[%s] Loaded version %s", PLUGIN_NAME, PLUGIN_VERSION);
    return true;
}

void obs_module_unload() {
    splitter::shutdownController();
    blog(LOG_INFO, "[%s] Unloaded", PLUGIN_NAME);
}
