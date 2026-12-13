cmake_minimum_required(VERSION 3.24)

project(YiLong16XGui VERSION 0.2.0 LANGUAGES CXX)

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
    qml/md3/Md3RingGauge.qml
    qml/md3/Md3FanCurveCanvas.qml
    qml/md3/Md3KeyboardPreview.qml
)

set(APP_PAGE_FILES
    qml/pages/HomePage.qml
    qml/pages/TuningPage.qml
    qml/pages/LightingPage.qml
    qml/pages/SystemPage.qml
)

set(APP_PLATFORM_SOURCES)
if(WIN32)
    list(APPEND APP_PLATFORM_SOURCES
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/yl16x.rc"
    )
endif()

qt_add_executable(YiLong16XGui WIN32 MACOSX_BUNDLE
    src/main.cpp
    src/backendbridge.h
    src/backendbridge.cpp
    ${APP_PLATFORM_SOURCES}
)

qt_add_qml_module(YiLong16XGui
    URI YiLong16X
    VERSION 1.0
    QML_FILES
        qml/Main.qml
        qml/ModeOsdWindow.qml
        ${APP_WIDGET_FILES}
        ${APP_PAGE_FILES}
)

if(MSVC)
    target_link_libraries(YiLong16XGui PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
    )
    target_link_options(YiLong16XGui PRIVATE
        "/WHOLEARCHIVE:md3Core"
        "/MANIFESTUAC:level='asInvoker' uiAccess='false'"
    )
elseif(MINGW OR (UNIX AND NOT APPLE))
    target_link_libraries(YiLong16XGui PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        -Wl,--whole-archive
        md3Core
        -Wl,--no-whole-archive
    )
elseif(APPLE)
    target_link_libraries(YiLong16XGui PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
    )
    target_link_options(YiLong16XGui PRIVATE "LINKER:SHELL:-force_load $<TARGET_FILE:md3Core>")
else()
    target_link_libraries(YiLong16XGui PRIVATE
        Qt6::Network
        Qt6::Quick
        Qt6::QuickControls2
        md3Core
    )
endif()

include(GNUInstallDirs)

set(YL16X_RUST_RELEASE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../target/release" CACHE PATH "Rust release output directory")

if(WIN32)
    set_target_properties(YiLong16XGui PROPERTIES WIN32_EXECUTABLE TRUE)
    # Flatten Windows install directory: place EXE/DLLs at install root with plugins/ and qml/ below
    set(QT_DEPLOY_BIN_DIR ".")
    set(QT_DEPLOY_LIB_DIR ".")
    set(QT_DEPLOY_PLUGINS_DIR "plugins")
    set(QT_DEPLOY_QML_DIR "qml")
    install(TARGETS YiLong16XGui RUNTIME DESTINATION ".")
    install(FILES
        "${YL16X_RUST_RELEASE_DIR}/yl16x_ffi.dll"
        "${YL16X_RUST_RELEASE_DIR}/yl16x.exe"
        DESTINATION "."
        OPTIONAL
    )
    qt_generate_deploy_qml_app_script(
        TARGET YiLong16XGui
        OUTPUT_SCRIPT deploy_script
        NO_TRANSLATIONS
        NO_COMPILER_RUNTIME
    )
    install(SCRIPT "${deploy_script}")
    install(SCRIPT "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/prune_deploy.cmake")
elseif(UNIX AND NOT APPLE)
    set_target_properties(YiLong16XGui PROPERTIES
        BUILD_RPATH "$ORIGIN"
        INSTALL_RPATH "$ORIGIN:$ORIGIN/../${CMAKE_INSTALL_LIBDIR}"
    )
    install(TARGETS YiLong16XGui RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
    install(PROGRAMS "${YL16X_RUST_RELEASE_DIR}/yl16x"
        DESTINATION "${CMAKE_INSTALL_BINDIR}"
        OPTIONAL
    )
    install(FILES "${YL16X_RUST_RELEASE_DIR}/libyl16x_ffi.so"
        DESTINATION "${CMAKE_INSTALL_LIBDIR}"
        OPTIONAL
    )
    install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/../linux/yl16x-control-center.desktop"
        DESTINATION "${CMAKE_INSTALL_DATAROOTDIR}/applications"
    )
    install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/../linux/yl16x-icon.svg"
        DESTINATION "${CMAKE_INSTALL_DATAROOTDIR}/icons/hicolor/scalable/apps"
        RENAME "yl16x-control-center.svg"
    )
endif()

qt_import_qml_plugins(YiLong16XGui)

# Standard CPack packaging (Windows MSI via WiX v4/v5: `cpack -G WIX -B dist`)
configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/../LICENSE"
    "${CMAKE_CURRENT_BINARY_DIR}/LICENSE.txt"
    COPYONLY
)
set(CPACK_PACKAGE_NAME "YiLong16X Control Center")
set(CPACK_PACKAGE_VENDOR "YiLong 16X Open Source")
set(CPACK_PACKAGE_VERSION "${PROJECT_VERSION}")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "Mechrevo YiLong 16X Hardware Control Center")
set(CPACK_PACKAGE_INSTALL_DIRECTORY "YiLong16X Control Center")
set(CPACK_PACKAGE_EXECUTABLES "YiLong16XGui;翼龙 16X 控制中心")
set(CPACK_CREATE_DESKTOP_LINKS "YiLong16XGui")
set(CPACK_RESOURCE_FILE_LICENSE "${CMAKE_CURRENT_BINARY_DIR}/LICENSE.txt")
if(WIN32)
    # Build tiny zero-dependency Win32 MSI Custom Action DLL for modern Explorer folder picker
    add_library(yl16x_wix_browse SHARED
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/wix_browse_ca.cpp"
    )
    target_link_libraries(yl16x_wix_browse PRIVATE msi ole32 shell32 user32 shlwapi)
    if(MSVC)
        set_property(TARGET yl16x_wix_browse PROPERTY MSVC_RUNTIME_LIBRARY "MultiThreaded")
        target_compile_options(yl16x_wix_browse PRIVATE /utf-8)
    endif()

    set(YL16X_WIX_BROWSE_DLL "${CMAKE_CURRENT_BINARY_DIR}/yl16x_wix_browse.dll")
    set(YL16X_WIX_UI_WXS "${CMAKE_CURRENT_BINARY_DIR}/WixUI_ModernInstallDir.wxs")
    configure_file(
        "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/WixUI_ModernInstallDir.wxs.in"
        "${YL16X_WIX_UI_WXS}"
        @ONLY
    )

    set(CPACK_GENERATOR "WIX")
    set(CPACK_WIX_VERSION 4)
    set(CPACK_WIX_CULTURES "zh-CN")
    set(CPACK_WIX_UPGRADE_GUID "9F43A7E2-6C5B-4D9A-9E12-7A4F2C81B516")
    set(CPACK_WIX_PRODUCT_ICON "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/yl16x.ico")
    set(CPACK_WIX_PROGRAM_MENU_FOLDER "翼龙 16X 控制中心")
    set(CPACK_WIX_TEMPLATE "${CMAKE_CURRENT_SOURCE_DIR}/../packaging/windows/WIX.template.in")
    set(CPACK_WIX_EXTRA_SOURCES "${YL16X_WIX_UI_WXS}")
endif()
include(CPack)
