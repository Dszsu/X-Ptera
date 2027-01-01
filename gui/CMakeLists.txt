cmake_minimum_required(VERSION 3.24)

file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/../VERSION" XPTERA_VERSION_LINES LIMIT_COUNT 1)
string(STRIP "${XPTERA_VERSION_LINES}" XPTERA_VERSION)
if(NOT XPTERA_VERSION MATCHES "^[0-9]+\\.[0-9]+\\.[0-9]+$")
    message(FATAL_ERROR "Invalid version '${XPTERA_VERSION}' in VERSION file (expected X.Y.Z)")
endif()

project(XPtera VERSION "${XPTERA_VERSION}" LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)

find_package(Qt6 6.8 REQUIRED COMPONENTS Network Quick QuickControls2)
qt_standard_project_setup(REQUIRES 6.8)

# Vendor Google material-color-utilities + md3.Core static QML module
set(MD3_SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/third_party/md3")
add_subdirectory("${MD3_SOURCE_DIR}/src/Core" md3Core_build)
target_compile_definitions(md3Core PRIVATE _USE_MATH_DEFINES)
if(MSVC)
    target_compile_options(md3Core PRIVATE /permissive /wd4576)
endif()

set(APP_WIDGET_FILES
    qml/md3/FastWheelHandler.qml
    qml/md3/Md3RingGauge.qml
    qml/md3/Md3FanCurveCanvas.qml
    qml/md3/Md3KeyboardPreview.qml
)

set(APP_PAGE_FILES
    qml/pages/HomePage.qml
    qml/pages/TuningPage.qml
    qml/pages/LightingPage.qml
    qml/pages/DisplayPage.qml
    qml/pages/SystemPage.qml
)

set(APP_PLATFORM_SOURCES)
if(WIN32)
    file(TO_CMAKE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/xptera.ico" XPTERA_ICON_PATH)
    set(XPTERA_RC_FILE "${CMAKE_CURRENT_BINARY_DIR}/xptera.rc")
    configure_file(
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/xptera.rc.in"
        "${XPTERA_RC_FILE}"
        @ONLY
    )
    list(APPEND APP_PLATFORM_SOURCES "${XPTERA_RC_FILE}")
endif()

qt_add_executable(XPtera WIN32 MACOSX_BUNDLE
    src/main.cpp
    src/backendbridge.h
    src/backendbridge.cpp
    src/displaycontroller.h
    src/displaycontroller.cpp
    ${APP_PLATFORM_SOURCES}
)

qt_add_qml_module(XPtera
    URI XPtera
    VERSION 1.0
    OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/qml/XPtera"
    QML_FILES
        qml/Main.qml
        qml/ModeOsdWindow.qml
        ${APP_WIDGET_FILES}
        ${APP_PAGE_FILES}
)

if(MSVC)
    target_link_libraries(XPtera PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
        mscms
    )
    target_link_options(XPtera PRIVATE
        "/WHOLEARCHIVE:md3Core"
        "/MANIFESTUAC:level='asInvoker' uiAccess='false'"
    )
elseif(MINGW OR (UNIX AND NOT APPLE))
    target_link_libraries(XPtera PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        -Wl,--whole-archive
        md3Core
        -Wl,--no-whole-archive
    )
elseif(APPLE)
    target_link_libraries(XPtera PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
    )
    target_link_options(XPtera PRIVATE "LINKER:SHELL:-force_load $<TARGET_FILE:md3Core>")
else()
    target_link_libraries(XPtera PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
    )
endif()

include(GNUInstallDirs)

set(XPTERA_RUST_RELEASE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../target/release" CACHE PATH "Rust release output directory")

if(WIN32)
    set_target_properties(XPtera PROPERTIES WIN32_EXECUTABLE TRUE)
    # Flatten Windows install directory: place EXE/DLLs at install root with plugins/ and qml/ below
    set(QT_DEPLOY_BIN_DIR ".")
    set(QT_DEPLOY_LIB_DIR ".")
    set(QT_DEPLOY_PLUGINS_DIR "plugins")
    set(QT_DEPLOY_QML_DIR "qml")
    install(TARGETS XPtera RUNTIME DESTINATION ".")
    install(FILES
        "${XPTERA_RUST_RELEASE_DIR}/xptera_ffi.dll"
        "${XPTERA_RUST_RELEASE_DIR}/xptera-cli.exe"
        DESTINATION "."
        OPTIONAL
    )
    qt_generate_deploy_qml_app_script(
        TARGET XPtera
        OUTPUT_SCRIPT deploy_script
        NO_TRANSLATIONS
        NO_COMPILER_RUNTIME
    )
    install(SCRIPT "${deploy_script}")
    install(SCRIPT "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/prune_deploy.cmake")
elseif(UNIX AND NOT APPLE)
    set_target_properties(XPtera PROPERTIES
        BUILD_RPATH "$ORIGIN"
        INSTALL_RPATH "$ORIGIN:$ORIGIN/../${CMAKE_INSTALL_LIBDIR}"
    )
    install(TARGETS XPtera RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
    install(PROGRAMS "${XPTERA_RUST_RELEASE_DIR}/xptera-cli"
        DESTINATION "${CMAKE_INSTALL_BINDIR}"
        OPTIONAL
    )
    install(FILES "${XPTERA_RUST_RELEASE_DIR}/libxptera_ffi.so"
        DESTINATION "${CMAKE_INSTALL_LIBDIR}"
        OPTIONAL
    )
    install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/linux/x-ptera.desktop"
        DESTINATION "${CMAKE_INSTALL_DATAROOTDIR}/applications"
    )
    install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/linux/x-ptera.svg"
        DESTINATION "${CMAKE_INSTALL_DATAROOTDIR}/icons/hicolor/scalable/apps"
        RENAME "x-ptera.svg"
    )
endif()

qt_import_qml_plugins(XPtera)

# Standard CPack packaging (Windows MSI via WiX v4/v5: `cpack -G WIX -B dist`)
configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/../LICENSE"
    "${CMAKE_CURRENT_BINARY_DIR}/LICENSE.txt"
    COPYONLY
)
set(CPACK_PACKAGE_NAME "X-Ptera")
set(CPACK_PACKAGE_VENDOR "X-Ptera Open Source")
set(CPACK_PACKAGE_VERSION "${PROJECT_VERSION}")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "X-Ptera — 机械革命 翼龙 16X 硬件控制中心")
set(CPACK_PACKAGE_INSTALL_DIRECTORY "X-Ptera")
set(CPACK_PACKAGE_EXECUTABLES "XPtera;X-Ptera")
set(CPACK_CREATE_DESKTOP_LINKS "XPtera")
set(CPACK_RESOURCE_FILE_LICENSE "${CMAKE_CURRENT_BINARY_DIR}/LICENSE.txt")
if(WIN32)
    # Build tiny zero-dependency Win32 MSI Custom Action DLL (modern Explorer folder picker + graceful close)
    add_library(xptera_wix_ca SHARED
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/xptera_wix_ca.cpp"
    )
    target_link_libraries(xptera_wix_ca PRIVATE msi ole32 shell32 user32 shlwapi)
    if(MSVC)
        set_property(TARGET xptera_wix_ca PROPERTY MSVC_RUNTIME_LIBRARY "MultiThreaded")
        target_compile_options(xptera_wix_ca PRIVATE /utf-8)
    endif()

    set(XPTERA_WIX_CA_DLL "${CMAKE_CURRENT_BINARY_DIR}/xptera_wix_ca.dll")
    set(XPTERA_WIX_UI_WXS "${CMAKE_CURRENT_BINARY_DIR}/WixUI_ModernInstallDir.wxs")
    configure_file(
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/WixUI_ModernInstallDir.wxs.in"
        "${XPTERA_WIX_UI_WXS}"
        @ONLY
    )

    set(CPACK_GENERATOR "WIX")
    set(CPACK_WIX_VERSION 4)
    set(CPACK_WIX_CULTURES "zh-CN")
    set(CPACK_WIX_UPGRADE_GUID "9F43A7E2-6C5B-4D9A-9E12-7A4F2C81B516")
    set(CPACK_WIX_PRODUCT_ICON "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/xptera.ico")
    set(CPACK_WIX_PROGRAM_MENU_FOLDER "X-Ptera")
    set(CPACK_WIX_TEMPLATE "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/WIX.template.in")
    set(CPACK_WIX_EXTRA_SOURCES "${XPTERA_WIX_UI_WXS}")
endif()
include(CPack)
