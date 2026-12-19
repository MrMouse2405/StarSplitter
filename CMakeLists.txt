cmake_minimum_required(VERSION 3.28...3.30)

include("${CMAKE_CURRENT_SOURCE_DIR}/cmake/common/bootstrap.cmake" NO_POLICY_SCOPE)

project(${_name} VERSION ${_version} LANGUAGES C CXX)

if(NOT WIN32)
  message(FATAL_ERROR "StarSplitter requires Windows WASAPI")
endif()
set(ENABLE_FRONTEND_API ON)
set(ENABLE_QT ON)

include(compilerconfig)
include(defaults)
include(helpers)

add_library(${CMAKE_PROJECT_NAME} MODULE)

find_package(libobs REQUIRED)

include(FetchContent)
FetchContent_Declare(
  miniaudio
  URL https://github.com/mackron/miniaudio/archive/refs/tags/0.11.26.tar.gz
  URL_HASH SHA256=838ba55a21c9142adf7b76bdc4351e5cd8b7ae128f46b25ec25f94ae9969c600
  SYSTEM
  EXCLUDE_FROM_ALL
)
FetchContent_MakeAvailable(miniaudio)
set_target_properties(miniaudio PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_link_libraries(${CMAKE_PROJECT_NAME} PRIVATE OBS::libobs miniaudio)

find_package(obs-frontend-api REQUIRED)
find_package(Qt6 REQUIRED COMPONENTS Network)
target_link_libraries(${CMAKE_PROJECT_NAME} PRIVATE OBS::obs-frontend-api Qt6::Network)
target_compile_definitions(${CMAKE_PROJECT_NAME} PRIVATE NOMINMAX QT_NO_KEYWORDS)

target_sources(${CMAKE_PROJECT_NAME} PRIVATE src/plugin-main.cpp src/playback.cpp src/windows-decoder.cpp src/controller.cpp)
target_link_libraries(${CMAKE_PROJECT_NAME} PRIVATE mfplat mfreadwrite mfuuid)
target_compile_features(${CMAKE_PROJECT_NAME} PRIVATE cxx_std_17)
target_compile_definitions(${CMAKE_PROJECT_NAME} PRIVATE
  PLUGIN_NAME="${PROJECT_NAME}"
  PLUGIN_VERSION="${PROJECT_VERSION}"
)

set_target_properties_plugin(${CMAKE_PROJECT_NAME} PROPERTIES OUTPUT_NAME ${_name})

find_program(CARGO cargo HINTS "$ENV{USERPROFILE}/.cargo/bin" REQUIRED)
find_program(FXC fxc HINTS
  "$ENV{WindowsSdkDir}/bin/${CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION}/x64"
  "C:/Program Files (x86)/Windows Kits/10/bin/${CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION}/x64"
  "C:/Program Files (x86)/Windows Kits/10/bin/${CMAKE_SYSTEM_VERSION}/x64" REQUIRED)
set(companion_dir "${CMAKE_BINARY_DIR}/rundir/$<CONFIG>/${PROJECT_NAME}/app")
file(GLOB_RECURSE companion_files CONFIGURE_DEPENDS companion/src/*.rs companion/src/*.svg)
add_custom_command(
  OUTPUT "${companion_dir}/StarSplitter.exe"
  COMMAND "${CMAKE_COMMAND}" -E env "GPUI_FXC_PATH=${FXC}" "${CARGO}" build --manifest-path "${CMAKE_SOURCE_DIR}/companion/Cargo.toml" --locked --release
          --target-dir "${CMAKE_SOURCE_DIR}/companion/target"
  COMMAND "${CMAKE_COMMAND}" -E make_directory "${companion_dir}"
  COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_SOURCE_DIR}/companion/target/release/StarSplitter.exe" "${companion_dir}/StarSplitter.exe"
  DEPENDS ${companion_files} companion/Cargo.toml companion/Cargo.lock
  VERBATIM
)
add_custom_target(companion DEPENDS "${companion_dir}/StarSplitter.exe")
add_dependencies(${PROJECT_NAME} companion)
install(PROGRAMS "${companion_dir}/StarSplitter.exe" DESTINATION "${PROJECT_NAME}/data/app")
install(FILES companion/COPYING companion/NOTICE.md DESTINATION "${PROJECT_NAME}/data/app")

add_executable(tone-test EXCLUDE_FROM_ALL tests/tone-test.cpp src/playback.cpp src/windows-decoder.cpp src/controller.cpp)
target_include_directories(tone-test PRIVATE src)
target_compile_definitions(tone-test PRIVATE NOMINMAX QT_NO_KEYWORDS STARSPLITTER_TEST)
target_link_libraries(tone-test PRIVATE OBS::libobs OBS::obs-frontend-api Qt6::Network miniaudio mfplat mfreadwrite mfuuid)
