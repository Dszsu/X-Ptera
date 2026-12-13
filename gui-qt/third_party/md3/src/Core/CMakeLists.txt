# Only compile the MD3 controls actually used by YiLong 16X Control Center
# (trims 28 unused QML controls, charts, pickers, and IconData.js from md3Core.lib & executable)
set(MD3_CORE_QML_FILES
    Controls/Button.qml
    Controls/Card.qml
    Controls/Chip.qml
    Controls/ColorPicker.qml
    Controls/Dialog.qml
    Controls/IconButton.qml
    Controls/Ripple.qml
    Controls/SegmentedButton.qml
    Controls/Slider.qml
    Controls/Snackbar.qml
    Controls/Switch.qml
    Styles/Theme.qml
)

qt_add_library(md3Core STATIC)

target_link_libraries(md3Core PRIVATE Qt6::Quick)
target_include_directories(md3Core PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/Cpp)

set_source_files_properties(Styles/Theme.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

target_sources(md3Core
    PRIVATE
        Cpp/stylemanager.cpp
        Cpp/stylemanager.h
        Cpp/colorhelper.cpp
        Cpp/colorhelper.h
)

qt_add_qml_module(md3Core
    URI md3.Core
    VERSION 1.0
    NO_PLUGIN
    OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/qml/md3/Core"
    NO_LINT
    QML_FILES
        ${MD3_CORE_QML_FILES}
    RESOURCES
        Styles/assets/MaterialIconsRound-Regular.otf
)

set(MCU_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../3rdparty/material-color-utilities")
target_include_directories(md3Core PRIVATE ${MCU_DIR})

# Only compile the material-color-utilities modules needed by SchemeVibrant & Hct
file(GLOB_RECURSE MCU_SOURCES
    "${MCU_DIR}/cam/*.cc"
    "${MCU_DIR}/contrast/*.cc"
    "${MCU_DIR}/dislike/*.cc"
    "${MCU_DIR}/dynamiccolor/*.cc"
    "${MCU_DIR}/palettes/*.cc"
    "${MCU_DIR}/utils/*.cc"
)
list(APPEND MCU_SOURCES "${MCU_DIR}/scheme/scheme_vibrant.cc")

list(FILTER MCU_SOURCES EXCLUDE REGEX "_test\\.cc$")
target_sources(md3Core PRIVATE ${MCU_SOURCES})
