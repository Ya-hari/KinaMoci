cmake_minimum_required(VERSION 3.16)

# KinaMoci の版(サーバーに伝える版)。正式な版は release-please が、先行版(1.1.0-rc.1 など)は
# ビルドの中で scripts/release/set-version.sh が書き換える。次の行の末尾の印は、書き換える行の目印なので消さない
set(KINAMOCI_VERSION "1.1.0") # x-release-please-version
# project() の版は数字だけ(CMake は -rc.1 などを受け付けない)。アドオンの設定ファイルの Version にも使う
string(REGEX MATCH "^[0-9]+\\.[0-9]+\\.[0-9]+" KINAMOCI_VERSION_NUMBER "${KINAMOCI_VERSION}")
project(fcitx5-kinamoci VERSION ${KINAMOCI_VERSION_NUMBER} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(KINAMOCI_BUILD_TESTS "Build C++ IPC client tests" ON)

find_package(Fcitx5Core REQUIRED)
find_package(nlohmann_json REQUIRED)

include(GNUInstallDirs)

set(FCITX5_ADDON_DIR "${CMAKE_INSTALL_LIBDIR}/fcitx5" CACHE PATH "fcitx5 addon install dir")
set(FCITX5_ADDON_CONF_DIR "${CMAKE_INSTALL_DATADIR}/fcitx5/addon" CACHE PATH "fcitx5 addon conf dir")
set(FCITX5_IM_CONF_DIR "${CMAKE_INSTALL_DATADIR}/fcitx5/inputmethod" CACHE PATH "fcitx5 inputmethod conf dir")

add_library(kinamoci_ipc_client STATIC
    src/ipc_client.cpp
)
target_include_directories(kinamoci_ipc_client PUBLIC
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)
target_link_libraries(kinamoci_ipc_client PUBLIC
    nlohmann_json::nlohmann_json
)
target_compile_definitions(kinamoci_ipc_client PUBLIC
    KINAMOCI_VERSION="${KINAMOCI_VERSION}"
)
set_target_properties(kinamoci_ipc_client PROPERTIES
    POSITION_INDEPENDENT_CODE ON
)

add_library(kinamoci MODULE
    src/kinamoci.cpp
)
set_target_properties(kinamoci PROPERTIES
    PREFIX ""
    CXX_VISIBILITY_PRESET hidden
)
target_link_libraries(kinamoci PRIVATE
    kinamoci_ipc_client
    Fcitx5::Core
)

configure_file(
    ${CMAKE_CURRENT_SOURCE_DIR}/data/kinamoci.conf.in
    ${CMAKE_CURRENT_BINARY_DIR}/kinamoci.conf
    @ONLY
)
configure_file(
    ${CMAKE_CURRENT_SOURCE_DIR}/data/kinamoci-im.conf.in
    ${CMAKE_CURRENT_BINARY_DIR}/kinamoci-im.conf
    @ONLY
)

install(TARGETS kinamoci
    LIBRARY DESTINATION "${FCITX5_ADDON_DIR}"
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/kinamoci.conf"
    DESTINATION "${FCITX5_ADDON_CONF_DIR}"
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/kinamoci-im.conf"
    DESTINATION "${FCITX5_IM_CONF_DIR}"
    RENAME "kinamoci.conf"
)
# 候補の窓のテーマ(使う人が、fcitx5 の設定で選ぶ)
install(DIRECTORY data/themes/kinamoci data/themes/kinamoci-dark
    DESTINATION "${CMAKE_INSTALL_DATADIR}/fcitx5/themes"
)

if(KINAMOCI_BUILD_TESTS)
    enable_testing()
    add_executable(kinamoci_ipc_client_test
        tests/ipc_client_test.cpp
    )
    target_link_libraries(kinamoci_ipc_client_test PRIVATE
        kinamoci_ipc_client
    )
    add_test(NAME kinamoci_ipc_client_test COMMAND kinamoci_ipc_client_test)
endif()
