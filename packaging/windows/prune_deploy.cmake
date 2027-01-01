# Post-deploy flattening & pruning for Windows MSI/install staging.
# Moves required Qt DLLs from bin/ to install root (next to XPtera.exe) and
# removes unused Qt DLLs, QML styles, debug tooling, and plugins.

set(_root "${CMAKE_INSTALL_PREFIX}")
if(NOT EXISTS "${_root}")
    return()
endif()

# Flatten windeployqt's bin/*.dll into install root next to XPtera.exe
if(EXISTS "${_root}/bin")
    file(GLOB _bin_dlls "${_root}/bin/*.dll")
    foreach(_dll IN LISTS _bin_dlls)
        get_filename_component(_name "${_dll}" NAME)
        file(RENAME "${_dll}" "${_root}/${_name}")
    endforeach()
    file(REMOVE_RECURSE "${_root}/bin")
endif()

set(_remove_files
    "${_root}/opengl32sw.dll"
    "${_root}/D3Dcompiler_47.dll"
    "${_root}/dxcompiler.dll"
    "${_root}/dxil.dll"
    "${_root}/Qt6Widgets.dll"
    "${_root}/Qt6Svg.dll"
    "${_root}/Qt6QuickEffects.dll"
    "${_root}/Qt6LabsFolderListModel.dll"
    "${_root}/Qt6QuickDialogs2.dll"
    "${_root}/Qt6QuickDialogs2QuickImpl.dll"
    "${_root}/Qt6QuickDialogs2Utils.dll"
    "${_root}/Qt6QuickControls2Fusion.dll"
    "${_root}/Qt6QuickControls2FusionStyleImpl.dll"
    "${_root}/Qt6QuickControls2Material.dll"
    "${_root}/Qt6QuickControls2MaterialStyleImpl.dll"
    "${_root}/Qt6QuickControls2Imagine.dll"
    "${_root}/Qt6QuickControls2ImagineStyleImpl.dll"
    "${_root}/Qt6QuickControls2Universal.dll"
    "${_root}/Qt6QuickControls2UniversalStyleImpl.dll"
    "${_root}/Qt6QuickControls2FluentWinUI3StyleImpl.dll"
    "${_root}/Qt6QuickControls2WindowsStyleImpl.dll"
    "${_root}/plugins/imageformats/qjpeg.dll"
    "${_root}/plugins/imageformats/qgif.dll"
    "${_root}/plugins/imageformats/qsvg.dll"
)

foreach(_f IN LISTS _remove_files)
    if(EXISTS "${_f}")
        file(REMOVE "${_f}")
    endif()
endforeach()

set(_remove_dirs
    "${_root}/qml/QtQuick/Controls/Fusion"
    "${_root}/qml/QtQuick/Controls/Material"
    "${_root}/qml/QtQuick/Controls/Imagine"
    "${_root}/qml/QtQuick/Controls/Universal"
    "${_root}/qml/QtQuick/Controls/FluentWinUI3"
    "${_root}/qml/QtQuick/Controls/Windows"
    "${_root}/qml/QtQuick/NativeStyle"
    "${_root}/qml/QtQuick/Dialogs"
    "${_root}/qml/QtQuick/Effects"
    "${_root}/qml/Qt"
    "${_root}/plugins/qmltooling"
    "${_root}/plugins/tls"
    "${_root}/plugins/networkinformation"
    "${_root}/plugins/generic"
    "${_root}/plugins/iconengines"
    "${_root}/plugins/styles"
)

foreach(_d IN LISTS _remove_dirs)
    if(EXISTS "${_d}")
        file(REMOVE_RECURSE "${_d}")
    endif()
endforeach()

# Ensure qt.conf resolves ./plugins and ./qml cleanly from the flattened install root
file(WRITE "${_root}/qt.conf" "[Paths]\nPrefix = .\nPlugins = plugins\nQmlImports = qml\n")
