# Stickler for Windows (and later Linux): Qt 6 Widgets on the Rust core (specs/apps/windows.md).
cmake_minimum_required(VERSION 3.24)
project(SticklerDesktop LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
# The Rust library is built against the release C runtime (/MD), so everything is.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")

find_package(Qt6 6.12 REQUIRED COMPONENTS Widgets Test)

include(FetchContent)
FetchContent_Declare(Corrosion GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git GIT_TAG v0.5.2)
FetchContent_MakeAvailable(Corrosion)

# The core, through its cxx bridge (core/cxx), whose build copies its headers to STICKLER_CXX_INCLUDE.
set(STICKLER_CXX_INCLUDE ${CMAKE_BINARY_DIR}/cxxbridge)
corrosion_import_crate(MANIFEST_PATH ${CMAKE_CURRENT_SOURCE_DIR}/../../core/cxx/Cargo.toml CRATES stickler-core-cxx PROFILE release)
corrosion_set_env_vars(stickler_core_cxx STICKLER_CXX_INCLUDE=${STICKLER_CXX_INCLUDE})

# The editor, shared by the app and the checks.
add_library(stickler_editor STATIC src/NoteEdit.cpp src/NoteEdit.h src/Bridge.h src/Objects.cpp src/Objects.h src/Text.cpp src/Text.h
    src/TableView.cpp src/TableView.h)
target_include_directories(stickler_editor PUBLIC src ${STICKLER_CXX_INCLUDE})
target_link_libraries(stickler_editor PUBLIC Qt6::Widgets stickler_core_cxx)
# The headers come from the Rust build, so it goes first.
add_dependencies(stickler_editor cargo-build_stickler_core_cxx)
if(WIN32)
    # What the core's dependencies call in Windows (sockets, certificates, Credential Manager).
    target_link_libraries(stickler_editor PUBLIC ws2_32 userenv bcrypt ntdll crypt32 secur32 ncrypt advapi32 ole32 oleaut32 propsys runtimeobject)
endif()

add_executable(stickler WIN32 src/main.cpp)
target_link_libraries(stickler PRIVATE stickler_editor)

enable_testing()
add_executable(editor_checks tests/EditorChecks.cpp)
target_link_libraries(editor_checks PRIVATE stickler_editor Qt6::Test)
add_test(NAME editor_checks COMMAND editor_checks)
set_tests_properties(editor_checks PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
